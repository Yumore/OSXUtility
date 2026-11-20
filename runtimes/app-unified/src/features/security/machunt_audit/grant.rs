const MAX_FIELD_BYTES: usize = 1024;

pub(super) struct TccGrant {
    pub(super) service: String,
    pub(super) client: String,
    pub(super) authorization: &'static str,
}

impl TccGrant {
    pub(super) fn parse(line: &[u8]) -> Option<Self> {
        let line = std::str::from_utf8(line).ok()?;
        let (service, remainder) = line.split_once('|')?;
        let (client, authorization) = remainder.split_once('|')?;
        if authorization.contains('|') || !matches!(authorization, "ALLOW" | "deny" | "set") {
            return None;
        }
        let service = decode_hex_field(service)?;
        let client = decode_hex_field(client)?;
        if service.is_empty() || client.is_empty() {
            return None;
        }
        let authorization = match authorization {
            "ALLOW" => "ALLOW",
            "deny" => "deny",
            "set" => "set",
            _ => return None,
        };
        Some(Self {
            service,
            client,
            authorization,
        })
    }
}

fn decode_hex_field(value: &str) -> Option<String> {
    if value.len() % 2 != 0 || value.len() / 2 > MAX_FIELD_BYTES {
        return None;
    }
    let bytes = value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let high = hex_value(pair[0])?;
            let low = hex_value(pair[1])?;
            Some((high << 4) | low)
        })
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}
