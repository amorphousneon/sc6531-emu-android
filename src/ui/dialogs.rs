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

/// Result of a native picker that may return zero or more paths.
#[derive(Clone, Debug, Default)]
pub struct DialogPathsResult {
    pub paths: Vec<PathBuf>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
enum PickSpec {
    ImageFile,
    SaveImage { suggested_name: String },
    KeymapFile,
    SaveKeymap { suggested_name: String },
    Directory { title: String },
    MultipleFiles,
}

/// Launch a non-blocking native open dialog filtered to `*.json` / `*.toml`.
pub fn pick_keymap_file_async(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
) -> Receiver<DialogPathsResult> {
    spawn_paths_pick(ctx, start_dir, PickSpec::KeymapFile)
}

/// Launch a non-blocking native save dialog for a custom keymap file.
pub fn pick_save_keymap_async(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
    suggested_name: impl Into<String>,
) -> Receiver<DialogPathsResult> {
    spawn_paths_pick(
        ctx,
        start_dir,
        PickSpec::SaveKeymap {
            suggested_name: suggested_name.into(),
        },
    )
}

/// Launch a non-blocking native open dialog filtered to `*.img`.
pub fn pick_image_file_async(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
) -> Receiver<DialogPathsResult> {
    spawn_paths_pick(ctx, start_dir, PickSpec::ImageFile)
}

/// Launch a non-blocking native save dialog with a suggested `.img` name.
pub fn pick_save_image_async(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
    suggested_name: impl Into<String>,
) -> Receiver<DialogPathsResult> {
    spawn_paths_pick(
        ctx,
        start_dir,
        PickSpec::SaveImage {
            suggested_name: suggested_name.into(),
        },
    )
}

/// Launch a non-blocking native directory picker.
pub fn pick_directory_async(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
    title: impl Into<String>,
) -> Receiver<DialogPathsResult> {
    spawn_paths_pick(
        ctx,
        start_dir,
        PickSpec::Directory {
            title: title.into(),
        },
    )
}

/// Launch a non-blocking multi-file picker.
pub fn pick_files_async(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
) -> Receiver<DialogPathsResult> {
    spawn_paths_pick(ctx, start_dir, PickSpec::MultipleFiles)
}

fn spawn_paths_pick(
    ctx: egui::Context,
    start_dir: Option<PathBuf>,
    spec: PickSpec,
) -> Receiver<DialogPathsResult> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = pick_paths_blocking(start_dir.as_deref(), &spec);
        if tx.send(result).is_ok() {
            ctx.request_repaint();
        }
    });
    rx
}

fn pick_paths_blocking(start_dir: Option<&Path>, spec: &PickSpec) -> DialogPathsResult {
    match try_kdialog_paths(start_dir, spec) {
        Ok(paths) => DialogPathsResult { paths, error: None },
        Err(kdialog_err) => match try_zenity_paths(start_dir, spec) {
            Ok(paths) => DialogPathsResult { paths, error: None },
            Err(zenity_err) => DialogPathsResult {
                paths: Vec::new(),
                error: Some(format!(
                    "File dialog unavailable (kdialog: {kdialog_err}; zenity: {zenity_err})"
                )),
            },
        },
    }
}

fn paths_dialog_title(spec: &PickSpec) -> &str {
    match spec {
        PickSpec::ImageFile => "Select FAT32 .img image",
        PickSpec::SaveImage { .. } => "Save FAT32 SD image as",
        PickSpec::KeymapFile => "Load custom keymap (.toml / .json)",
        PickSpec::SaveKeymap { .. } => "Save custom keymap as",
        PickSpec::Directory { title } => title,
        PickSpec::MultipleFiles => "Add files to SD image",
    }
}

fn start_with_slash(start: &Path) -> String {
    let mut dir = start.to_string_lossy().into_owned();
    if !dir.ends_with('/') {
        dir.push('/');
    }
    dir
}

fn try_kdialog_paths(start_dir: Option<&Path>, spec: &PickSpec) -> Result<Vec<PathBuf>, String> {
    let start = dialog_start(start_dir);
    let mut cmd = Command::new("kdialog");
    cmd.arg("--title").arg(paths_dialog_title(spec));
    match spec {
        PickSpec::ImageFile => {
            cmd.arg("--getopenfilename")
                .arg(&start)
                .arg("*.img|SD card images (*.img)");
        }
        PickSpec::SaveImage { suggested_name } => {
            let mut suggested = start.clone();
            suggested.push(suggested_name);
            cmd.arg("--getsavefilename")
                .arg(&suggested)
                .arg("*.img|SD card images (*.img)");
        }
        PickSpec::KeymapFile => {
            cmd.arg("--getopenfilename")
                .arg(&start)
                .arg("*.toml *.json|Keymap files (*.toml *.json)");
        }
        PickSpec::SaveKeymap { suggested_name } => {
            let mut suggested = start.clone();
            suggested.push(suggested_name);
            cmd.arg("--getsavefilename")
                .arg(&suggested)
                .arg("*.toml *.json|Keymap files (*.toml *.json)");
        }
        PickSpec::Directory { .. } => {
            cmd.arg("--getexistingdirectory").arg(&start);
        }
        PickSpec::MultipleFiles => {
            cmd.arg("--multiple")
                .arg("--separate-output")
                .arg("--getopenfilename")
                .arg(&start)
                .arg("*|All files (*)");
        }
    }
    interpret_paths("kdialog", cmd.output())
}

fn try_zenity_paths(start_dir: Option<&Path>, spec: &PickSpec) -> Result<Vec<PathBuf>, String> {
    let start = dialog_start(start_dir);
    let mut cmd = Command::new("zenity");
    cmd.arg("--file-selection")
        .arg(format!("--title={}", paths_dialog_title(spec)));
    match spec {
        PickSpec::ImageFile => {
            cmd.arg("--file-filter=SD card images (*.img) | *.img");
            cmd.arg(format!("--filename={}", start_with_slash(&start)));
        }
        PickSpec::SaveImage { suggested_name } => {
            let suggested = start.join(suggested_name);
            cmd.arg("--save")
                .arg("--confirm-overwrite")
                .arg("--file-filter=SD card images (*.img) | *.img");
            cmd.arg(format!("--filename={}", suggested.display()));
        }
        PickSpec::KeymapFile => {
            cmd.arg("--file-filter=Keymap files (*.toml, *.json) | *.toml *.json");
            cmd.arg(format!("--filename={}", start_with_slash(&start)));
        }
        PickSpec::SaveKeymap { suggested_name } => {
            let suggested = start.join(suggested_name);
            cmd.arg("--save")
                .arg("--confirm-overwrite")
                .arg("--file-filter=Keymap files (*.toml, *.json) | *.toml *.json");
            cmd.arg(format!("--filename={}", suggested.display()));
        }
        PickSpec::Directory { .. } => {
            cmd.arg("--directory");
            cmd.arg(format!("--filename={}", start_with_slash(&start)));
        }
        PickSpec::MultipleFiles => {
            cmd.arg("--multiple")
                .arg("--separate-output")
                .arg("--file-filter=All files | *");
            cmd.arg(format!("--filename={}", start_with_slash(&start)));
        }
    }
    interpret_paths("zenity", cmd.output())
}

fn parse_path_lines(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn interpret_paths(
    program: &str,
    output: io::Result<std::process::Output>,
) -> Result<Vec<PathBuf>, String> {
    let output = output.map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            "not installed".to_string()
        } else {
            e.to_string()
        }
    })?;
    if output.status.success() {
        Ok(parse_path_lines(&String::from_utf8_lossy(&output.stdout)))
    } else if output.status.code() == Some(1) {
        // Standard cancel/escape exit code for both kdialog and zenity.
        Ok(Vec::new())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_path_lines_handles_single_multiple_and_blank_output() {
        assert_eq!(parse_path_lines(""), Vec::<PathBuf>::new());
        assert_eq!(parse_path_lines("  \n\n"), Vec::<PathBuf>::new());
        assert_eq!(
            parse_path_lines("/tmp/one.img\n"),
            vec![PathBuf::from("/tmp/one.img")]
        );
        assert_eq!(
            parse_path_lines("/tmp/a b.bin\n/tmp/c d.bin\n\n"),
            vec![
                PathBuf::from("/tmp/a b.bin"),
                PathBuf::from("/tmp/c d.bin")
            ]
        );
    }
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
