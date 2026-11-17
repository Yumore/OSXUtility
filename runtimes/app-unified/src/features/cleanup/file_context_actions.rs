use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FileContextAction {
    Copy,
    Open,
    Reveal,
}

pub(crate) fn execute(action: FileContextAction, path: &Path) -> Result<(), String> {
    if action == FileContextAction::Copy {
        return Ok(());
    }
    if action == FileContextAction::Open && !path.is_file() {
        return Err("Only files can be opened from this menu.".to_owned());
    }
    let target = if path.exists() {
        path
    } else if action == FileContextAction::Reveal {
        path.parent()
            .filter(|parent| parent.exists())
            .ok_or_else(|| "The selected path and its parent folder no longer exist.".to_owned())?
    } else {
        return Err("The selected path no longer exists.".to_owned());
    };

    #[cfg(windows)]
    {
        let mut command = Command::new("explorer.exe");
        match action {
            FileContextAction::Copy => unreachable!(),
            FileContextAction::Open => {
                command.arg(target);
            }
            FileContextAction::Reveal if target.is_file() => {
                command.arg("/select,").arg(target);
            }
            FileContextAction::Reveal => {
                command.arg(target);
            }
        }
        return spawn(command, "Explorer");
    }

    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("open");
        match action {
            FileContextAction::Copy => unreachable!(),
            FileContextAction::Open => {
                command.arg(target);
            }
            FileContextAction::Reveal if target.is_file() => {
                command.arg("-R").arg(target);
            }
            FileContextAction::Reveal => {
                command.arg(target);
            }
        }
        return spawn(command, "Finder");
    }

    #[cfg(target_os = "linux")]
    {
        let target = match action {
            FileContextAction::Copy => unreachable!(),
            FileContextAction::Open => target,
            FileContextAction::Reveal if target.is_file() => target
                .parent()
                .filter(|parent| parent.exists())
                .ok_or_else(|| "The selected file has no existing parent folder.".to_owned())?,
            FileContextAction::Reveal => target,
        };
        let mut command = Command::new("xdg-open");
        command.arg(target);
        return spawn(command, "the file manager");
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (action, target);
        Err("File actions are unsupported on this platform.".to_owned())
    }
}

fn spawn(mut command: Command, application: &str) -> Result<(), String> {
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not start {application}: {error}"))
}
