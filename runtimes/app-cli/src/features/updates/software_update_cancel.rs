use app_core::cancellation::CancellationToken;

#[cfg(windows)]
mod console {
    use super::CancellationToken;
    use std::sync::OnceLock;

    static CANCELLATION: OnceLock<CancellationToken> = OnceLock::new();

    type ConsoleHandler = unsafe extern "system" fn(u32) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<ConsoleHandler>, add: i32) -> i32;
    }

    pub fn install(cancellation: CancellationToken) -> Result<(), String> {
        CANCELLATION
            .set(cancellation)
            .map_err(|_| "CLI 取消处理器已初始化。".to_owned())?;
        let installed = unsafe { SetConsoleCtrlHandler(Some(handle_console_control), 1) };
        if installed == 0 {
            return Err("无法安装 Ctrl+C 取消处理器。".to_owned());
        }
        Ok(())
    }

    unsafe extern "system" fn handle_console_control(event: u32) -> i32 {
        let Some(cancellation) = CANCELLATION.get() else {
            return 0;
        };
        if cancel_for_console_event(event, cancellation) {
            1
        } else {
            0
        }
    }

    fn cancel_for_console_event(event: u32, cancellation: &CancellationToken) -> bool {
        const CTRL_C_EVENT: u32 = 0;
        const CTRL_BREAK_EVENT: u32 = 1;
        if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            cancellation.cancel();
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    mod tests {
        use super::cancel_for_console_event;
        use app_core::cancellation::CancellationToken;

        #[test]
        fn control_c_and_break_cancel_while_close_events_continue_shutdown() {
            for event in [0, 1] {
                let cancellation = CancellationToken::default();
                assert!(cancel_for_console_event(event, &cancellation));
                assert!(cancellation.is_cancelled());
            }

            let cancellation = CancellationToken::default();
            assert!(!cancel_for_console_event(2, &cancellation));
            assert!(!cancellation.is_cancelled());
        }
    }
}

#[cfg(windows)]
pub fn install_console_cancellation_handler(cancellation: CancellationToken) -> Result<(), String> {
    console::install(cancellation)
}

#[cfg(not(windows))]
pub fn install_console_cancellation_handler(
    _cancellation: CancellationToken,
) -> Result<(), String> {
    Ok(())
}
