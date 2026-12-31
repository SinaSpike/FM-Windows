//! حذف به سطل بازیافت همراه با امکان برگرداندن.
use std::{path::PathBuf, time::{SystemTime, UNIX_EPOCH}};
use trash::{TrashItem, os_limited};

fn key(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// حذف می‌کند و موارد ساخته‌شده در سطل را (برای Ctrl+Z) برمی‌گرداند.
pub fn delete(paths: &[PathBuf]) -> (Result<(), String>, Vec<TrashItem>) {
    let start = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) - 3;
    let result = trash::delete_all(paths).map_err(|e| e.to_string());
    let wanted: Vec<String> = paths.iter().map(|p| key(p)).collect();
    let mut found: Vec<TrashItem> = os_limited::list().unwrap_or_default();
    found.retain(|i| i.time_deleted >= start && wanted.contains(&key(&i.original_path())));
    // از هر مسیر فقط تازه‌ترین
    found.sort_by_key(|i| std::cmp::Reverse(i.time_deleted));
    let mut seen = std::collections::HashSet::new();
    found.retain(|i| seen.insert(key(&i.original_path())));
    (result, found)
}

pub fn restore(items: Vec<TrashItem>) -> Result<(), String> {
    os_limited::restore_all(items).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_then_restore() {
        // پوشه‌ی آزمایشی در خانه تا سطل بازیافت معمول استفاده شود
        let dir = dirs::home_dir().unwrap().join(format!(".fm-trash-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("آزمایش.txt");
        std::fs::write(&file, "x").unwrap();
        let (result, items) = delete(std::slice::from_ref(&file));
        assert!(result.is_ok() && !file.exists() && items.len() == 1, "{result:?} {}", items.len());
        restore(items).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "x");
    }
}
