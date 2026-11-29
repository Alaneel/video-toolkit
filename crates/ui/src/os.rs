//! Handing files to the operating system: open them with their default app,
//! or show them in the file manager.
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Button label for revealing a file, in the platform's own words.
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(target_os = "windows") {
        "Show in Explorer"
    } else {
        "Show in folder"
    }
}

/// Open a file or folder with its default application.
pub fn open(path: &Path) -> io::Result<()> {
    if cfg!(target_os = "macos") {
        spawn(Command::new("open").arg(path))
    } else if cfg!(target_os = "windows") {
        spawn(Command::new("explorer").arg(path))
    } else {
        spawn(Command::new("xdg-open").arg(path))
    }
}

/// Show `path` in the file manager, selected where the platform supports it
/// (Finder and Explorer). Elsewhere the containing folder opens.
pub fn reveal(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        spawn(Command::new("open").arg("-R").arg(path))
    }
    #[cfg(target_os = "windows")]
    {
        // Explorer parses its own command line, so `/select,` and the quoted
        // path must reach it unescaped.
        use std::os::windows::process::CommandExt;
        let mut argument = std::ffi::OsString::from("/select,\"");
        argument.push(path.as_os_str());
        argument.push("\"");
        spawn(Command::new("explorer").raw_arg(argument))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        open(path.parent().unwrap_or(path))
    }
}

/// Settings file in the per-user configuration folder, shared by both windows.
pub fn config_file(name: &str) -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "video-toolkit", "VideoToolKit")
        .map(|dirs| dirs.config_dir().join(name))
}

/// Start a helper without a console and reap it in the background, so quick
/// launchers like `open` do not linger as zombie processes.
fn spawn(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn reveal_label_names_the_platform_file_manager() {
        let label = super::reveal_label();
        assert!(label.starts_with("Show in "));
        if cfg!(target_os = "macos") {
            assert_eq!(label, "Show in Finder");
        }
    }

    #[test]
    fn config_files_live_in_one_app_folder() {
        if let (Some(a), Some(b)) = (
            super::config_file("appearance.json"),
            super::config_file("recent-commands.json"),
        ) {
            assert_eq!(a.parent(), b.parent());
            assert!(a.ends_with("appearance.json"));
        }
    }
}
