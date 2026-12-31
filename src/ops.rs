//! عملیات فایل: کپی با حل تداخل، حذف، برگرداندن و انجام دوباره، عکس‌ها، فیلتر و گروه‌بندی.
use crate::{
    App, Dialog, Filter, Msg, Pane, Special, Tab, Undo, archive,
    fs_ops::{self, Entry},
    icons::{self, Icon},
    sysclip, trashbin,
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    time::SystemTime,
};

pub const KINDS: [(&str, &str); 9] = [
    ("All", "همه"), ("Folders", "پوشه‌ها"), ("Pictures", "تصاویر"), ("Videos", "ویدیوها"), ("Audio", "صدا"),
    ("Documents", "اسناد"), ("Archives", "فشرده‌ها"), ("Code", "کد"), ("Programs", "برنامه‌ها"),
];
pub const DATES: [(&str, &str); 5] = [("Any time", "هر زمان"), ("Today", "امروز"), ("7 days", "۷ روز"), ("30 days", "۳۰ روز"), ("This year", "یک سال")];
pub const SIZES: [(&str, &str); 4] = [("Any size", "هر حجم"), ("< 1 MB", "زیر ۱ مگ"), ("1–100 MB", "۱ تا ۱۰۰ مگ"), ("> 100 MB", "بالای ۱۰۰ مگ")];

fn kind_of(e: &Entry) -> u8 {
    if e.is_dir {
        return 1;
    }
    match icons::for_file(&e.ext()).0 {
        Icon::Image => 2,
        Icon::Video => 3,
        Icon::Music => 4,
        Icon::Doc => 5,
        Icon::Archive => 6,
        Icon::Code => 7,
        Icon::App => 8,
        _ => 0,
    }
}

fn age_days(time: Option<SystemTime>, now: SystemTime) -> u64 {
    time.map_or(u64::MAX, |t| now.duration_since(t).map_or(0, |d| d.as_secs() / 86_400))
}

pub fn passes(f: &Filter, e: &Entry, tags: &[(usize, PathBuf)], now: SystemTime) -> bool {
    if f.kind != 0 && kind_of(e) != f.kind {
        return false;
    }
    let limit = match f.date {
        1 => 1,
        2 => 7,
        3 => 30,
        4 => 365,
        _ => u64::MAX,
    };
    if f.date != 0 && age_days(e.modified, now) >= limit {
        return false;
    }
    let size_ok = match f.size {
        1 => !e.is_dir && e.size < 1 << 20,
        2 => !e.is_dir && (1 << 20..=100 << 20).contains(&e.size),
        3 => !e.is_dir && e.size > 100 << 20,
        _ => true,
    };
    let ext = f.ext.trim().trim_start_matches('.').to_lowercase();
    size_ok
        && f.tag.is_none_or(|n| tags.iter().any(|t| t.0 == n && t.1 == e.path))
        && (ext.is_empty() || ext.split([' ', ',']).filter(|x| !x.is_empty()).any(|x| e.name.to_lowercase().ends_with(&format!(".{}", x.trim_start_matches('.')))))
}

/// (ترتیب گروه، عنوان)
pub fn group_of(by: u8, e: &Entry, now: SystemTime, fa: bool) -> (i64, String) {
    let t = |en: &str, p: &str| if fa { p.to_string() } else { en.to_string() };
    match by {
        1 if e.is_dir => (0, t("Folders", "پوشه‌ها")),
        1 => (1, if e.ext().is_empty() { t("Other", "سایر") } else { e.ext().to_uppercase() }),
        2 => match age_days(e.modified, now) {
            0 => (0, t("Today", "امروز")),
            1..7 => (1, t("This week", "این هفته")),
            7..30 => (2, t("This month", "این ماه")),
            30..365 => (3, t("This year", "امسال")),
            _ => (4, t("Older", "قدیمی‌تر")),
        },
        _ if e.is_dir => (0, t("Folders", "پوشه‌ها")),
        _ => match e.size {
            s if s > 1 << 30 => (1, t("Huge (over 1 GB)", "خیلی بزرگ (بالای ۱ گیگ)")),
            s if s > 10 << 20 => (2, t("Large (10 MB – 1 GB)", "بزرگ (۱۰ مگ تا ۱ گیگ)")),
            s if s > 100 << 10 => (3, t("Medium (100 KB – 10 MB)", "متوسط (۱۰۰ کیلو تا ۱۰ مگ)")),
            _ => (4, t("Small (under 100 KB)", "کوچک (زیر ۱۰۰ کیلو)")),
        },
    }
}

/// آیا می‌شود `target` را پیش از کپی `src` کنار گذاشت؟ اگر خود منبع یا پوشه‌ی بالای آن باشد نه.
fn replaceable(src: &Path, target: &Path) -> bool {
    match (std::fs::canonicalize(src), std::fs::canonicalize(target)) {
        (Ok(s), Ok(t)) => !s.starts_with(&t),
        _ => false,
    }
}

/// برعکسِ یک عملیات را انجام می‌دهد و چیزی را برمی‌گرداند که دوباره برعکسش کند.
fn reverse(undo: Undo) -> (Result<(), String>, Option<Undo>) {
    match undo {
        Undo::Moved(list) => {
            let (mut inverse, mut errors) = (vec![], vec![]);
            for (now, old) in list.iter().rev() {
                match fs_ops::move_back(now, old) {
                    Ok(()) => inverse.push((old.clone(), now.clone())),
                    Err(e) => errors.push(e.to_string()),
                }
            }
            let result = if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) };
            (result, (!inverse.is_empty()).then_some(Undo::Moved(inverse)))
        }
        Undo::Created(list) => {
            let (result, items) = trashbin::delete(&list);
            (result, (!items.is_empty()).then_some(Undo::Trashed(items)))
        }
        Undo::Trashed(items) => {
            let paths: Vec<PathBuf> = items.iter().map(|i| i.original_path()).collect();
            match trashbin::restore(items) {
                Ok(()) => (Ok(()), Some(Undo::Created(paths))),
                Err(e) => (Err(e), None),
            }
        }
    }
}

impl App {
    pub fn history(&mut self, redo: bool) {
        let stack = if redo { &mut self.redo } else { &mut self.undo };
        let Some(entry) = stack.pop() else {
            self.status = if redo { self.t("Nothing to redo", "چیزی برای انجام دوباره نیست") } else { self.t("Nothing to undo", "چیزی برای برگرداندن نیست") }.into();
            return;
        };
        let title = if redo { self.t("Redoing", "انجام دوباره") } else { self.t("Undoing", "در حال برگرداندن") };
        self.run_job(title, vec![], move |_| reverse(entry));
        if let Some(job) = self.jobs.last_mut() {
            job.stack = if redo { 2 } else { 1 };
        }
    }

    pub fn delete(&mut self, paths: Vec<PathBuf>, permanent: bool) {
        let title = self.t("Deleting", "در حال حذف");
        self.run_job(title, vec![], move |progress| {
            if permanent {
                let mut errors = vec![];
                for p in &paths {
                    if !progress(0) {
                        break;
                    }
                    if let Err(e) = fs_ops::remove(p) {
                        errors.push(e.to_string());
                    }
                }
                (if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) }, None)
            } else {
                let (result, items) = trashbin::delete(&paths);
                (result, (!items.is_empty()).then_some(Undo::Trashed(items)))
            }
        });
    }

    pub fn transfer(&mut self, paths: Vec<PathBuf>, dir: PathBuf, cut: bool) {
        if archive::split(&dir).is_some() {
            self.status = self.t("Archives are read-only", "فایل فشرده فقط‌خواندنی است").into();
            return;
        }
        let names: Vec<String> = paths
            .iter()
            .filter(|p| p.parent() != Some(dir.as_path()) && p.exists())
            .filter_map(|p| p.file_name().filter(|n| dir.join(n).exists()).map(|n| n.to_string_lossy().into_owned()))
            .collect();
        if self.set.ask_conflict && !names.is_empty() {
            self.dialog = Some(Dialog::Conflict { paths, dir, cut, names });
        } else {
            self.do_transfer(paths, dir, cut, false);
        }
    }

    /// `replace`: مورد هم‌نام قبلی به سطل بازیافت می‌رود؛ وگرنه هر دو می‌مانند.
    pub fn do_transfer(&mut self, paths: Vec<PathBuf>, dir: PathBuf, cut: bool, replace: bool) {
        let title = self.t(if cut { "Moving" } else { "Copying" }, if cut { "در حال انتقال" } else { "در حال کپی" });
        self.run_job(title, paths.clone(), move |progress| {
            let (mut moved, mut created, mut errors) = (vec![], vec![], vec![]);
            for p in &paths {
                let result = match archive::split(p) {
                    Some((file, inner)) if !inner.is_empty() => archive::extract(&file, &inner, &dir, progress).map(|new| {
                        created.push(new);
                        None
                    }),
                    _ => {
                        if replace && let Some(name) = p.file_name() {
                            let target = dir.join(name);
                            if target.exists() && replaceable(p, &target) && let (Err(e), _) = trashbin::delete(std::slice::from_ref(&target)) {
                                errors.push(e);
                                continue;
                            }
                        }
                        fs_ops::transfer(p, &dir, cut, progress)
                    }
                };
                match result {
                    Ok(Some(new)) if cut => moved.push((new, p.clone())),
                    Ok(Some(new)) => created.push(new),
                    Ok(None) => {}
                    Err(e) => {
                        let stop = e.kind() == std::io::ErrorKind::Interrupted;
                        errors.push(e.to_string());
                        if stop {
                            break;
                        }
                    }
                }
            }
            let undo = if !moved.is_empty() { Some(Undo::Moved(moved)) } else { (!created.is_empty()).then_some(Undo::Created(created)) };
            (if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) }, undo)
        });
    }

    /// چسباندن متن کلیپ‌بورد به صورت فایل تازه
    pub fn paste_text(&mut self, dir: PathBuf) {
        let Some(text) = sysclip::read_text().filter(|t| !t.is_empty()) else { return };
        let title = self.t("Pasting", "در حال چسباندن");
        self.run_job(title, vec![], move |_| {
            let target = fs_ops::free_name(&dir.join("Pasted text.txt"));
            match std::fs::File::create_new(&target).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes())) {
                Ok(()) => (Ok(()), Some(Undo::Created(vec![target]))),
                Err(e) => (Err(e.to_string()), None),
            }
        });
    }

    /// چرخاندن یا تبدیل عکس‌ها. اصل فایل دست نمی‌خورد.
    pub fn images(&mut self, rotate: Option<u16>, convert: Option<&'static str>) {
        let paths: Vec<PathBuf> = self.selection().into_iter().filter(|p| is_picture(p)).collect();
        if paths.is_empty() {
            return;
        }
        let title = self.t("Saving pictures", "ذخیره‌ی عکس‌ها");
        self.run_job(title, vec![], move |progress| {
            let (mut created, mut errors) = (vec![], vec![]);
            for p in &paths {
                if !progress(0) {
                    break;
                }
                match save_picture(p, rotate, convert) {
                    Ok(new) => created.push(new),
                    Err(e) => errors.push(e),
                }
            }
            let undo = (!created.is_empty()).then_some(Undo::Created(created));
            (if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) }, undo)
        });
    }

    pub fn open_other(&mut self, path: PathBuf) {
        if self.panes.len() < 2 {
            let id = self.id();
            self.panes.push(Pane { tabs: vec![Tab::new(id, Some(path))], current: 0, address: None });
            self.reload(1);
            return;
        }
        let other = 1 - self.active;
        let tab = self.panes[other].tab_mut();
        let old = std::mem::replace(&mut tab.path, Some(path));
        tab.back.push(old);
        tab.forward.clear();
        tab.entries.clear();
        tab.view.clear();
        tab.selected.clear();
        tab.special = None;
        self.reload(other);
    }

    /// در هر پنل چیزهایی را انتخاب می‌کند که در دیگری نیستند یا حجمشان فرق دارد.
    pub fn compare(&mut self) {
        if self.panes.len() < 2 {
            self.status = self.t("Open the second pane first (F3)", "اول پنل دوم را باز کنید (F3)").into();
            return;
        }
        let snapshot: Vec<Vec<(String, u64, bool)>> =
            self.panes.iter().map(|p| p.tab().entries.iter().map(|e| (e.name.to_lowercase(), e.size, e.is_dir)).collect()).collect();
        let mut differences = 0;
        for (i, pane) in self.panes.iter_mut().enumerate() {
            let other = &snapshot[1 - i];
            let tab = pane.tab_mut();
            tab.selected = tab
                .view
                .iter()
                .map(|&n| &tab.entries[n])
                .filter(|e| !other.iter().any(|o| o.0 == e.name.to_lowercase() && o.2 == e.is_dir && (e.is_dir || o.1 == e.size)))
                .map(|e| e.path.clone())
                .collect();
            differences += tab.selected.len();
        }
        self.status = format!("{differences} {}", self.t("differences selected", "تفاوت انتخاب شد"));
    }

    /// صفحه‌ی تنظیمات یا سطل بازیافت در یک تب
    pub fn open_page(&mut self, page: Special) {
        let pane = &self.panes[self.active];
        if let Some(n) = pane.tabs.iter().position(|t| t.special.as_ref() == Some(&page)) {
            self.panes[self.active].current = n;
        } else {
            self.add_tab(None);
            self.panes[self.active].tab_mut().special = Some(page.clone());
        }
        if page == Special::Trash {
            self.refresh_trash();
        }
    }

    pub fn refresh_trash(&self) {
        self.spawn(|| Msg::Trash(trash::os_limited::list().unwrap_or_default()));
    }

    pub fn restore_trash(&mut self, indices: Vec<usize>) {
        let items: Vec<_> = indices.iter().filter_map(|&i| self.trash.get(i).cloned()).collect();
        if items.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = items.iter().map(|i| i.original_path()).collect();
        let title = self.t("Restoring", "در حال بازیابی");
        self.run_job(title, vec![], move |_| match trashbin::restore(items) {
            Ok(()) => (Ok(()), Some(Undo::Created(paths))),
            Err(e) => (Err(e), None),
        });
    }

    pub fn purge_trash(&mut self, indices: Vec<usize>) {
        let items: Vec<_> = if indices.is_empty() { self.trash.clone() } else { indices.iter().filter_map(|&i| self.trash.get(i).cloned()).collect() };
        if items.is_empty() {
            return;
        }
        let title = self.t("Deleting", "در حال حذف");
        self.run_job(title, vec![], move |_| (trash::os_limited::purge_all(items).map_err(|e| e.to_string()), None));
    }

    pub fn split_tab(&mut self, i: usize) {
        if self.panes.len() > 1 || self.panes[0].tabs.len() < 2 || i >= self.panes[0].tabs.len() {
            return;
        }
        let pane = &mut self.panes[0];
        let tab = pane.tabs.remove(i);
        if pane.current >= pane.tabs.len() || i < pane.current {
            pane.current = pane.current.saturating_sub(1);
        }
        tab.cancel.store(false, Relaxed);
        self.panes.push(Pane { tabs: vec![tab], current: 0, address: None });
        self.active = 1;
    }

    pub fn pin_name(&self, path: &Path) -> String {
        if let Some((_, name)) = self.set.pin_names.iter().find(|p| p.0 == path) {
            return name.clone();
        }
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
    }

    /// فهرست یک پوشه برای نمای ستونی (در پس‌زمینه)
    pub fn column(&mut self, dir: &Path) -> Option<&Vec<Entry>> {
        if !self.columns.contains_key(dir) {
            self.columns.insert(dir.to_owned(), vec![]);
            let dir = dir.to_owned();
            self.spawn(move || {
                let entries = fs_ops::list(&dir).unwrap_or_default();
                Msg::Column(dir, entries)
            });
        }
        self.columns.get(dir)
    }
}

pub fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| matches!(e.to_string_lossy().to_lowercase().as_str(), "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "ico"))
}

fn save_picture(path: &Path, rotate: Option<u16>, convert: Option<&str>) -> Result<PathBuf, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut img = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| fail(&e))?
        .decode()
        .map_err(|e| fail(&e))?;
    img = match rotate {
        Some(90) => img.rotate90(),
        Some(270) => img.rotate270(),
        Some(180) => img.rotate180(),
        _ => img,
    };
    let old = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // GIF متحرک و ICO را هنگام چرخاندن به PNG ذخیره می‌کنیم
    let ext = convert.map(str::to_owned).unwrap_or(match old.as_str() {
        "jpg" | "jpeg" | "png" | "bmp" => old,
        _ => "png".into(),
    });
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if rotate.is_some() { format!("{stem} (rotated).{ext}") } else { format!("{stem}.{ext}") };
    let target = fs_ops::free_name(&path.with_file_name(name));
    if ext == "jpg" || ext == "jpeg" {
        img = image::DynamicImage::ImageRgb8(img.to_rgb8());
    }
    img.save(&target).map_err(|e| fail(&e))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fm-ops-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn undo_then_redo_a_move() {
        let dir = temp("redo");
        let (old, new) = (dir.join("a"), dir.join("b"));
        std::fs::write(&new, "x").unwrap();
        let (result, inverse) = reverse(Undo::Moved(vec![(new.clone(), old.clone())]));
        assert!(result.is_ok() && old.exists() && !new.exists());
        let (result, _) = reverse(inverse.unwrap());
        assert!(result.is_ok() && new.exists() && !old.exists());
    }

    #[test]
    fn never_replace_a_folder_that_holds_the_source() {
        let dir = temp("replace");
        std::fs::create_dir_all(dir.join("a/a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        assert!(!replaceable(&dir.join("a/a"), &dir.join("a")));
        assert!(!replaceable(&dir.join("a"), &dir.join("a")));
        assert!(replaceable(&dir.join("b"), &dir.join("a")));
    }

    #[test]
    fn search_words_and_extensions() {
        let q = fs_ops::Query::new("Report 2026 ext:tar.gz");
        assert!(q.matches("2026-report.TAR.GZ"));
        assert!(!q.matches("report-2026.zip"));
        assert!(!q.matches("report.tar.gz"));
    }

    #[test]
    fn rotated_picture_is_a_new_file() {
        let dir = temp("rotate");
        let file = dir.join("p.png");
        let _ = std::fs::remove_file(dir.join("p (rotated).png"));
        image::RgbImage::new(4, 2).save(&file).unwrap();
        let new = save_picture(&file, Some(90), None).unwrap();
        assert_ne!(new, file);
        assert_eq!(image::image_dimensions(&new).unwrap(), (2, 4));
        assert_eq!(image::image_dimensions(&file).unwrap(), (4, 2));
    }
}
