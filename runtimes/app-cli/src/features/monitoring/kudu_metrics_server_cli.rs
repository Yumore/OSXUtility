use app_core::cancellation::CancellationToken;
use app_core::kudu_metrics::{format_prometheus, KuduMetricsProvider};
use app_platform_windows::WindowsKuduMetrics;
use serde_json::json;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

const DEFAULT_PORT: u16 = 9100;
const MAX_REQUEST_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MetricsServerAction {
    Help,
    Version,
    Serve { port: i128 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MetricsServerCommand {
    action: MetricsServerAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        MetricsServerAction::Help => {
            println!("Usage: kudu --cli metrics-server [--port <port>]")
        }
        MetricsServerAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        MetricsServerAction::Serve { port } => {
            if let Err((code, message)) = serve(port, command.json, command.quiet) {
                return Err(reported_error(args, code, &message));
            }
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<MetricsServerCommand, String> {
    let mut json = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut port = i128::from(DEFAULT_PORT);
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--verbose" | "--include-cache-resets" | "--include-maintenance" => {}
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--port" => {
                if let Some(value) = args.get(index + 1) {
                    if !value.starts_with('-') || parse_integer_prefix(value).is_some() {
                        if let Some(parsed) = parse_integer_prefix(value) {
                            if parsed != 0 {
                                port = parsed;
                            }
                        }
                        index += 1;
                    }
                }
            }
            value if value.starts_with('-') => {
                return Err(format!("不支持的 metrics-server 参数：{value}"));
            }
            _ => return Err("kudu --cli metrics-server 不接受位置参数。".to_owned()),
        }
        index += 1;
    }
    let action = if help {
        MetricsServerAction::Help
    } else if version {
        MetricsServerAction::Version
    } else {
        MetricsServerAction::Serve { port }
    };
    Ok(MetricsServerCommand {
        action,
        json,
        quiet,
    })
}

fn parse_integer_prefix(value: &str) -> Option<i128> {
    let trimmed = value.trim_start();
    let (sign, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (-1i128, rest),
        None => match trimmed.strip_prefix('+') {
            Some(rest) => (1i128, rest),
            None => (1i128, trimmed),
        },
    };
    let digits = digits
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i128>().ok()?.checked_mul(sign)
}

fn serve(requested_port: i128, json_output: bool, quiet: bool) -> Result<(), (u8, String)> {
    let port = u16::try_from(requested_port)
        .map_err(|_| (1, format!("Invalid port: {requested_port}")))?;
    let listener = bind_listener(port).map_err(|error| (1, describe_bind_error(port, &error)))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| (1, format!("无法设置 metrics-server 监听器：{error}")))?;
    if !quiet {
        let message = format!("Prometheus metrics server listening on http://0.0.0.0:{port}/metrics\nPress Ctrl+C to stop.");
        if json_output {
            eprintln!("{message}");
        } else {
            println!("{message}");
        }
    }
    let cancellation = CancellationToken::default();
    crate::software_update_cancel::install_console_cancellation_handler(cancellation.clone())
        .map_err(|message| (1, message))?;
    while !cancellation.is_cancelled() {
        match listener.accept() {
            Ok((stream, _address)) => handle_connection(stream),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => return Err((1, format!("metrics-server 接受连接失败：{error}"))),
        }
    }
    Ok(())
}

fn bind_listener(port: u16) -> std::io::Result<TcpListener> {
    let ipv6 = SocketAddr::from((Ipv6Addr::UNSPECIFIED, port));
    match TcpListener::bind(ipv6) {
        Ok(listener) => Ok(listener),
        Err(ipv6_error) => {
            let ipv4 = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
            TcpListener::bind(ipv4).map_err(|ipv4_error| {
                if ipv4_error.kind() == std::io::ErrorKind::AddrInUse {
                    ipv4_error
                } else {
                    std::io::Error::new(
                        ipv4_error.kind(),
                        format!("IPv6 bind failed ({ipv6_error}); IPv4 bind failed ({ipv4_error})"),
                    )
                }
            })
        }
    }
}

fn handle_connection(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let Some(path) = read_request_path(&mut stream) else {
        let response = HttpResponse::new(
            400,
            "Bad Request",
            "text/plain; charset=utf-8",
            "Bad Request\n".to_owned(),
        );
        let _ = write_response(&mut stream, &response);
        return;
    };
    let response = match path.as_str() {
        "/metrics" => match WindowsKuduMetrics.collect(crate::KUDU_CLI_VERSION) {
            Ok(metrics) => HttpResponse::ok(
                "text/plain; version=0.0.4; charset=utf-8",
                format_prometheus(&metrics),
            ),
            Err(error) => HttpResponse::new(
                500,
                "Internal Server Error",
                "text/plain; charset=utf-8",
                format!("Error collecting metrics: {error}\n"),
            ),
        },
        "/health" => HttpResponse::ok("application/json", "{\"status\":\"ok\"}".to_owned()),
        _ => HttpResponse::new(
            404,
            "Not Found",
            "text/plain; charset=utf-8",
            "Not Found\n".to_owned(),
        ),
    };
    let _ = write_response(&mut stream, &response);
}

fn read_request_path(stream: &mut TcpStream) -> Option<String> {
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let count = stream.read(&mut chunk).ok()?;
        if count == 0 {
            break;
        }
        if request.len().saturating_add(count) > MAX_REQUEST_BYTES {
            return None;
        }
        request.extend_from_slice(&chunk[..count]);
        if request.windows(2).any(|window| window == b"\r\n") {
            break;
        }
    }
    let request = std::str::from_utf8(&request).ok()?;
    let mut parts = request.lines().next()?.split_ascii_whitespace();
    let _method = parts.next()?;
    let path = parts.next()?;
    Some(path.to_owned())
}

fn report_error<T>(
    args: &[String],
    code: u8,
    kind: &str,
    message: &str,
) -> Result<T, (u8, String)> {
    if args.iter().any(|argument| argument == "--json") {
        println!("{}", json!({ "error": kind, "message": message }));
        Err((code, String::new()))
    } else {
        Err((code, message.to_owned()))
    }
}

fn reported_error(args: &[String], code: u8, message: &str) -> (u8, String) {
    if args.iter().any(|argument| argument == "--json") {
        println!("{}", json!({ "error": message }));
        (code, String::new())
    } else {
        (code, message.to_owned())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct HttpResponse {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    body: String,
}

impl HttpResponse {
    fn new(status: u16, reason: &'static str, content_type: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type,
            body,
        }
    }

    fn ok(content_type: &'static str, body: String) -> Self {
        Self::new(200, "OK", content_type, body)
    }
}

fn write_response(stream: &mut TcpStream, response: &HttpResponse) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        response.status,
        response.reason,
        response.content_type,
        response.body.len(),
        response.body
    )
}

fn describe_bind_error(port: u16, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => format!("Port {port} is already in use"),
        std::io::ErrorKind::PermissionDenied => {
            format!("Permission denied for port {port} (try a port >= 1024)")
        }
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        describe_bind_error, parse_command, parse_integer_prefix, read_request_path, HttpResponse,
    };
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn parses_default_custom_and_invalid_ports() {
        assert_eq!(
            parse_command(&[]).unwrap().action,
            super::MetricsServerAction::Serve { port: 9100 }
        );
        assert_eq!(
            parse_command(&["--port".to_owned(), "9123".to_owned()])
                .unwrap()
                .action,
            super::MetricsServerAction::Serve { port: 9123 }
        );
        assert_eq!(
            parse_command(&["--port".to_owned(), "0".to_owned()])
                .unwrap()
                .action,
            super::MetricsServerAction::Serve { port: 9100 }
        );
        assert_eq!(
            parse_command(&["--port".to_owned(), "invalid".to_owned()])
                .unwrap()
                .action,
            super::MetricsServerAction::Serve { port: 9100 }
        );
        assert_eq!(
            parse_command(&["--port".to_owned(), "9123suffix".to_owned()])
                .unwrap()
                .action,
            super::MetricsServerAction::Serve { port: 9123 }
        );
        assert_eq!(
            parse_command(&["--port".to_owned(), "--json".to_owned()]).unwrap(),
            super::MetricsServerCommand {
                action: super::MetricsServerAction::Serve { port: 9100 },
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&["--port".to_owned(), "65536".to_owned()])
                .unwrap()
                .action,
            super::MetricsServerAction::Serve { port: 65536 }
        );
        assert_eq!(
            parse_command(&["--port".to_owned(), "-1".to_owned()])
                .unwrap()
                .action,
            super::MetricsServerAction::Serve { port: -1 }
        );
        assert_eq!(parse_integer_prefix("  +91suffix"), Some(91));
    }

    #[test]
    fn routes_by_path_without_rejecting_non_get_methods() {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let mut client = TcpStream::connect(address).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        client
            .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        assert_eq!(read_request_path(&mut server).as_deref(), Some("/health"));

        let mut client = TcpStream::connect(address).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        client.write_all(b"POST /metrics HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(read_request_path(&mut server).as_deref(), Some("/metrics"));
    }

    #[test]
    fn bind_errors_keep_legacy_messages() {
        assert_eq!(
            describe_bind_error(9100, &std::io::Error::from(std::io::ErrorKind::AddrInUse)),
            "Port 9100 is already in use"
        );
        let response = HttpResponse::ok("application/json", "{\"status\":\"ok\"}".to_owned());
        assert_eq!(response.status, 200);
        assert_eq!(response.reason, "OK");
    }
}
