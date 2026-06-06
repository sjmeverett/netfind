use std::io::Write as _;
use std::process::{Command, Stdio};

/// Detect available clipboard command.
pub fn detect_cmd() -> Option<&'static str> {
    let candidates = ["pbcopy", "xclip", "xsel", "wl-copy"];

    candidates.into_iter().find(|cmd| {
        Command::new("which")
            .arg(cmd)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// Copy text to clipboard using the detected command.
pub fn copy(cmd: &str, text: &str) -> bool {
    let mut child = match cmd {
        "xsel" => Command::new(cmd)
            .arg("--clipboard")
            .arg("--input")
            .stdin(Stdio::piped())
            .spawn(),
        "xclip" => Command::new(cmd)
            .args(["-selection", "clipboard"])
            .stdin(Stdio::piped())
            .spawn(),
        _ => Command::new(cmd).stdin(Stdio::piped()).spawn(),
    };

    match child {
        Ok(ref mut child) => {
            if let Some(stdin) = child.stdin.as_mut() {
                let _ = stdin.write_all(text.as_bytes());
            }

            child.wait().is_ok_and(|status| status.success())
        }
        Err(_) => false,
    }
}
