//! کلیپ‌بورد مشترک با File Explorer (فرمت CF_HDROP).
use std::path::PathBuf;

#[cfg(windows)]
pub fn write(paths: &[PathBuf], cut: bool) -> bool {
    use clipboard_win::{Clipboard, raw, register_format};
    let Ok(_open) = Clipboard::new_attempts(10) else { return false };
    let list: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    if raw::empty().is_err() || raw::set_file_list(&list).is_err() {
        return false;
    }
    if let Some(format) = register_format("Preferred DropEffect") {
        let effect: u32 = if cut { 2 } else { 5 };
        let _ = raw::set_without_clear(format.get(), &effect.to_le_bytes());
    }
    true
}

/// (مسیرها، آیا «برش» بوده)
#[cfg(windows)]
pub fn read() -> Option<(Vec<PathBuf>, bool)> {
    use clipboard_win::{Clipboard, raw, register_format};
    let _open = Clipboard::new_attempts(10).ok()?;
    let mut paths = Vec::new();
    raw::get_file_list_path(&mut paths).ok()?;
    let mut effect = Vec::new();
    if let Some(format) = register_format("Preferred DropEffect") {
        let _ = raw::get_vec(format.get(), &mut effect);
    }
    let cut = effect.first().is_some_and(|b| b & 2 != 0);
    (!paths.is_empty()).then_some((paths, cut))
}

#[cfg(windows)]
pub fn clear() {
    if let Ok(_open) = clipboard_win::Clipboard::new_attempts(10) {
        let _ = clipboard_win::raw::empty();
    }
}

#[cfg(not(windows))]
pub fn write(_paths: &[PathBuf], _cut: bool) -> bool {
    false
}
#[cfg(not(windows))]
pub fn read() -> Option<(Vec<PathBuf>, bool)> {
    None
}
#[cfg(not(windows))]
pub fn clear() {}

#[cfg(windows)]
pub fn read_text() -> Option<String> {
    clipboard_win::get_clipboard_string().ok().map(|s| s.trim().to_owned())
}
#[cfg(not(windows))]
pub fn read_text() -> Option<String> {
    None
}
