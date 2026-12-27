//! Native file picker helpers using `kdialog` or `zenity` (zero extra crates).
//!
//! The dialog runs on a short-lived helper thread so the emulation worker and
//! egui repaint loop never block while the user browses for a `.bin` file.

use eframe::egui;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Debug, Default)]
pub struct DialogResult {
    pub path: Option<PathBuf>,
    pub error: Option<String>,
}

/// Launch a non-blocking native open dialog filtered to `*.bin` / `*.img`.
pub fn pick_bin_file_async(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
) -> Receiver<DialogResult> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = pick_bin_file_blocking(start_dir.as_deref());
        if tx.send(result).is_ok() {
            ctx.request_repaint();
        }
    });
    rx
}

fn pick_bin_file_blocking(start_dir: Option<&Path>) -> DialogResult {
    let (path, error) = match try_kdialog(start_dir) {
        Ok(path) => (path, None),
        Err(kdialog_err) => match try_zenity(start_dir) {
            Ok(path) => (path, None),
            Err(zenity_err) => (
                None,
                Some(format!(
                    "File dialog unavailable (kdialog: {kdialog_err}; zenity: {zenity_err})"
                )),
            ),
        },
    };
    DialogResult { path, error }
}

fn dialog_start(start_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = start_dir {
        if dir.is_dir() {
            return dir.to_path_buf();
        }
        if let Some(parent) = dir.parent()
            && parent.is_dir()
        {
            return parent.to_path_buf();
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn try_kdialog(start_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let start = dialog_start(start_dir);
    let output = Command::new("kdialog")
        .arg("--title")
        .arg("Select .bin or .img file")
        .arg("--getopenfilename")
        .arg(&start)
        .arg("*.bin *.img|Binary files (*.bin *.img)")
        .output();
    interpret_output("kdialog", output)
}

fn try_zenity(start_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let start = dialog_start(start_dir);
    let mut cmd = Command::new("zenity");
    cmd.arg("--file-selection")
        .arg("--title=Select .bin or .img file")
        .arg("--file-filter=Binary files (*.bin *.img) | *.bin *.img");
    let mut dir = start.to_string_lossy().into_owned();
    if !dir.ends_with('/') {
        dir.push('/');
    }
    cmd.arg(format!("--filename={dir}"));
    interpret_output("zenity", cmd.output())
}

fn interpret_output(
    program: &str,
    output: io::Result<std::process::Output>,
) -> Result<Option<PathBuf>, String> {
    let output = output.map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            "not installed".to_string()
        } else {
            e.to_string()
        }
    })?;
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(PathBuf::from(trimmed)))
        }
    } else if output.status.code() == Some(1) {
        // Standard cancel/escape exit code for both kdialog and zenity.
        Ok(None)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        if msg.is_empty() {
            Err(format!("{program} exited with {}", output.status))
        } else {
            Err(msg.to_string())
        }
    }
}
