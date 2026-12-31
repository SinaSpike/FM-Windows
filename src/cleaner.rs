//! پاک‌سازی فایل‌های اضافه. اصل کار: فقط پوشه‌های شناخته‌شده‌ی موقت و کش، هر فایل جدا
//! نشان داده می‌شود، چیزی بدون انتخاب و تأیید کاربر پاک نمی‌شود، و میانبر پوشه‌ها دنبال نمی‌شود.
use crate::{
    shared::{self, Theme},
    text, trashbin,
    theme::human_size,
};
use eframe::egui::{self, Ui, vec2};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    time::{Duration, SystemTime},
};

#[derive(Clone)]
pub struct Item {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

pub struct Category {
    pub name: (&'static str, &'static str),
    pub about: (&'static str, &'static str),
    pub roots: Vec<PathBuf>,
    /// فقط فایل‌هایی که نامشان چنین شروع می‌شود (خالی: همه)
    pub prefix: &'static str,
    /// فایل‌های تازه‌تر از این دست نمی‌خورند
    pub age: Duration,
    pub items: Vec<Item>,
    pub open: bool,
}

const DAY: Duration = Duration::from_secs(24 * 3600);
const LIMIT: usize = 100_000;

fn category(name: (&'static str, &'static str), about: (&'static str, &'static str), roots: Vec<PathBuf>, prefix: &'static str, age: Duration) -> Category {
    Category { name, about, roots, prefix, age, items: vec![], open: false }
}

/// پوشه‌های کش مرورگرهای مبتنی بر Chromium (فقط کش؛ رمز، تاریخچه و کوکی دست نمی‌خورند)
fn browser_caches(local: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for base in [r"Google/Chrome/User Data", r"Microsoft/Edge/User Data", r"BraveSoftware/Brave-Browser/User Data"] {
        for profile in std::fs::read_dir(local.join(base)).into_iter().flatten().flatten() {
            let name = profile.file_name().to_string_lossy().into_owned();
            if name == "Default" || name.starts_with("Profile ") {
                out.push(profile.path().join("Cache/Cache_Data"));
                out.push(profile.path().join("Code Cache"));
            }
        }
    }
    for profile in std::fs::read_dir(local.join("Mozilla/Firefox/Profiles")).into_iter().flatten().flatten() {
        out.push(profile.path().join("cache2"));
    }
    out
}

pub fn categories() -> Vec<Category> {
    let local = dirs::data_local_dir().unwrap_or_default();
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from);
    let mut list = vec![
        category(("Temporary files", "فایل‌های موقت"), ("Left behind by programs; older than one day.", "باقی‌مانده‌ی برنامه‌ها؛ قدیمی‌تر از یک روز."), vec![std::env::temp_dir()], "", DAY),
        category(("Windows temporary files", "فایل‌های موقت ویندوز"), ("Only the ones your account is allowed to delete.", "فقط آن‌هایی که حساب شما اجازه‌ی حذفشان را دارد."), windows.map(|w| w.join("Temp")).into_iter().collect(), "", DAY),
        category(("Browser caches", "کش مرورگرها"), ("Downloaded again when needed. Passwords and history are not touched.", "دوباره دانلود می‌شود. رمزها و تاریخچه دست نمی‌خورند."), browser_caches(&local), "", DAY),
        category(("Crash dumps and error reports", "گزارش‌های خطا"), ("Only useful for debugging a crash.", "فقط برای بررسی کرش برنامه‌ها."), vec![local.join("CrashDumps"), local.join("Microsoft/Windows/WER")], "", DAY),
        category(("Thumbnail cache", "کش تصویرهای کوچک"), ("Windows builds it again.", "ویندوز دوباره می‌سازد."), vec![local.join("Microsoft/Windows/Explorer")], "thumbcache_", Duration::ZERO),
        category(("Graphics shader cache", "کش شیدر گرافیک"), ("Built again by games and apps.", "بازی‌ها و برنامه‌ها دوباره می‌سازند."), vec![local.join("D3DSCache")], "", DAY),
    ];
    // بدون متغیر محیطی، مسیر نسبی می‌شود؛ چنین مسیری هرگز اسکن نمی‌شود
    for c in &mut list {
        c.roots.retain(|r| r.is_absolute() && r.parent().is_some_and(|p| p.parent().is_some()));
    }
    list
}

/// همه‌ی فایل‌های واقعی زیر ریشه‌ها. symlink و junction نه دنبال می‌شوند نه فهرست.
pub fn scan(c: &Category, now: SystemTime) -> Vec<Item> {
    let mut out = vec![];
    let mut queue: Vec<PathBuf> = c.roots.iter().filter(|r| std::fs::symlink_metadata(r).is_ok_and(|m| m.is_dir())).cloned().collect();
    while let Some(dir) = queue.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(meta) = e.path().symlink_metadata() else { continue };
            if meta.is_dir() {
                // کش تصویر کوچک فقط در خود پوشه است
                if c.prefix.is_empty() {
                    queue.push(e.path());
                }
            } else if meta.is_file() && e.file_name().to_string_lossy().starts_with(c.prefix) {
                let modified = meta.modified().unwrap_or(now);
                if now.duration_since(modified).unwrap_or_default() >= c.age {
                    out.push(Item { path: e.path(), size: meta.len(), modified });
                    if out.len() >= LIMIT {
                        break;
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

/// پیش از حذف دوباره بررسی می‌شود: هنوز همان فایل است و واقعاً داخل ریشه‌ی خودش.
pub fn still_safe(item: &Item, roots: &[PathBuf]) -> bool {
    let Ok(meta) = item.path.symlink_metadata() else { return false };
    if !meta.is_file() || meta.len() != item.size || meta.modified().ok() != Some(item.modified) {
        return false;
    }
    let Ok(real) = item.path.canonicalize() else { return false };
    roots.iter().filter_map(|r| r.canonicalize().ok()).any(|r| real.starts_with(r))
}

/// (تعداد پاک‌شده، حجم، ردشده‌ها)
fn clean(chosen: Vec<(Item, Vec<PathBuf>)>, forever: bool) -> (usize, u64, usize) {
    let (mut done, mut bytes, mut skipped) = (0, 0, 0);
    let safe: Vec<Item> = chosen.into_iter().filter_map(|(item, roots)| still_safe(&item, &roots).then_some(item).or_else(|| { skipped += 1; None })).collect();
    if forever {
        for item in safe {
            // فایلی که برنامه‌ای بازش کرده حذف نمی‌شود و همین درست است
            if std::fs::remove_file(&item.path).is_ok() {
                done += 1;
                bytes += item.size;
            } else {
                skipped += 1;
            }
        }
    } else {
        for chunk in safe.chunks(200) {
            let paths: Vec<PathBuf> = chunk.iter().map(|i| i.path.clone()).collect();
            let _ = trashbin::delete(&paths);
            for item in chunk {
                if item.path.exists() {
                    skipped += 1;
                } else {
                    done += 1;
                    bytes += item.size;
                }
            }
        }
    }
    (done, bytes, skipped)
}

enum State {
    Scanning(Receiver<Vec<Category>>),
    Ready,
    Cleaning(Receiver<(usize, u64, usize)>),
}

struct App {
    theme: Theme,
    list: Vec<Category>,
    chosen: HashSet<PathBuf>,
    state: State,
    forever: bool,
    confirm: bool,
    result: String,
}

fn start_scan(ctx: &egui::Context) -> State {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let now = SystemTime::now();
        let mut list = categories();
        for c in &mut list {
            c.items = scan(c, now);
        }
        let _ = tx.send(list);
        ctx.request_repaint();
    });
    State::Scanning(rx)
}

pub fn run() -> eframe::Result {
    shared::run("FM Cleaner", [760.0, 620.0], |ctx| {
        Box::new(App { theme: Theme::new(ctx), list: vec![], chosen: HashSet::new(), state: start_scan(ctx), forever: false, confirm: false, result: String::new() })
    })
}

impl App {
    fn selected(&self) -> (usize, u64) {
        self.list.iter().flat_map(|c| &c.items).filter(|i| self.chosen.contains(&i.path)).fold((0, 0), |(n, s), i| (n + 1, s + i.size))
    }

    fn rows(&mut self, ui: &mut Ui) {
        let persian = self.theme.set.persian;
        let pick = |pair: (&'static str, &'static str)| if persian { pair.1 } else { pair.0 };
        let dim = self.theme.pal.dim;
        for n in 0..self.list.len() {
            let c = &self.list[n];
            let total: u64 = c.items.iter().map(|i| i.size).sum();
            let ticked = c.items.iter().filter(|i| self.chosen.contains(&i.path)).count();
            let (name, about, count, open) = (pick(c.name), pick(c.about), c.items.len(), c.open);
            ui.horizontal(|ui| {
                let mut all = count > 0 && ticked == count;
                if ui.add_enabled(count > 0, egui::Checkbox::without_text(&mut all).indeterminate(ticked > 0 && ticked < count)).changed() {
                    for i in &self.list[n].items {
                        if all {
                            self.chosen.insert(i.path.clone());
                        } else {
                            self.chosen.remove(&i.path);
                        }
                    }
                }
                ui.label(text::job(name, 15.0, self.theme.pal.text));
                ui.label(text::job(&format!("{count} · {}", human_size(total)), 13.0, dim));
                if count > 0 && ui.small_button(if open { "▲" } else { "▼" }).clicked() {
                    self.list[n].open = !open;
                }
            });
            ui.label(text::job(about, 12.0, dim));
            if self.list[n].open {
                // هر فایل با مسیر کامل؛ فقط ردیف‌های دیده‌شده رسم می‌شوند
                let items = &self.list[n].items;
                let chosen = &mut self.chosen;
                egui::ScrollArea::vertical().id_salt(("junk", n)).max_height(240.0).show_rows(ui, 20.0, items.len(), |ui, range| {
                    for item in &items[range] {
                        ui.horizontal(|ui| {
                            ui.add_space(20.0);
                            let mut on = chosen.contains(&item.path);
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    chosen.insert(item.path.clone());
                                } else {
                                    chosen.remove(&item.path);
                                }
                            }
                            ui.label(format!("{:>9}", human_size(item.size)));
                            ui.add(egui::Label::new(item.path.display().to_string()).truncate()).on_hover_text(item.path.display().to_string());
                        });
                    }
                });
            }
            ui.separator();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.theme.follow(&ctx);
        match &self.state {
            State::Scanning(rx) => {
                if let Ok(list) = rx.try_recv() {
                    self.list = list;
                    self.chosen.clear();
                    self.state = State::Ready;
                }
            }
            State::Cleaning(rx) => {
                if let Ok((done, bytes, skipped)) = rx.try_recv() {
                    self.result = if self.theme.set.persian {
                        format!("{done} فایل ({}) پاک شد؛ {skipped} مورد در حال استفاده یا تغییرکرده بود و دست نخورد.", human_size(bytes))
                    } else {
                        format!("Removed {done} files ({}); left {skipped} that were in use or had changed.", human_size(bytes))
                    };
                    self.state = start_scan(&ctx);
                }
            }
            State::Ready => {}
        }
        let persian = self.theme.set.persian;
        let t = |en: &'static str, fa: &'static str| if persian { fa } else { en };
        let text_color = self.theme.pal.text;
        egui::CentralPanel::default().show(ui, |ui| {
            if !self.result.is_empty() {
                ui.label(text::job(&self.result, 13.0, self.theme.pal.accent));
            }
            let busy = !matches!(self.state, State::Ready);
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let what = if matches!(self.state, State::Scanning(_)) { t("Analyzing…", "در حال آنالیز…") } else { t("Cleaning…", "در حال پاک‌سازی…") };
                    ui.label(text::job(what, 14.0, text_color));
                });
                return;
            }
            let (count, size) = self.selected();
            ui.horizontal(|ui| {
                let label = format!("{} · {count} · {}", t("Clean selected", "پاک کردن انتخاب‌شده‌ها"), human_size(size));
                if ui.add_enabled(count > 0, egui::Button::new(text::job(&label, 14.0, text_color)).min_size(vec2(0.0, 30.0))).clicked() {
                    self.confirm = true;
                }
                if ui.button(text::job(t("Analyze again", "آنالیز دوباره"), 14.0, text_color)).clicked() {
                    self.result.clear();
                    self.state = start_scan(&ctx);
                }
            });
            ui.checkbox(&mut self.forever, t("Delete permanently (frees space now; cannot be undone)", "حذف دائمی (فضا همین حالا آزاد می‌شود؛ برگشت ندارد)"));
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.rows(ui));
        });
        if self.confirm {
            let (count, size) = self.selected();
            egui::Window::new(t("Clean?", "پاک شود؟")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
                let what = if self.forever { t("Deleted permanently", "برای همیشه حذف می‌شوند") } else { t("Moved to the Recycle Bin", "به سطل بازیافت می‌روند") };
                ui.label(text::job(&format!("{count} · {} · {what}", human_size(size)), 14.0, text_color));
                ui.horizontal(|ui| {
                    if ui.button(text::job(t("Yes", "بله"), 14.0, text_color)).clicked() {
                        let chosen: Vec<(Item, Vec<PathBuf>)> = self.list.iter().flat_map(|c| c.items.iter().filter(|i| self.chosen.contains(&i.path)).map(|i| (i.clone(), c.roots.clone()))).collect();
                        let (tx, rx) = channel();
                        let (ctx, forever) = (ctx.clone(), self.forever);
                        std::thread::spawn(move || {
                            let _ = tx.send(clean(chosen, forever));
                            ctx.request_repaint();
                        });
                        self.state = State::Cleaning(rx);
                        self.confirm = false;
                    }
                    if ui.button(text::job(t("Cancel", "لغو"), 14.0, text_color)).clicked() {
                        self.confirm = false;
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_stays_inside() {
        let base = std::env::temp_dir().join(format!("fm-clean-test-{}", std::process::id()));
        let (junk, keep) = (base.join("junk/sub"), base.join("keep"));
        std::fs::create_dir_all(&junk).unwrap();
        std::fs::create_dir_all(&keep).unwrap();
        std::fs::write(junk.join("a.tmp"), "123").unwrap();
        std::fs::write(keep.join("important.txt"), "x").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&keep, base.join("junk/link")).unwrap();
            std::os::unix::fs::symlink(keep.join("important.txt"), base.join("junk/file-link")).unwrap();
        }
        let mut c = category(("t", "t"), ("t", "t"), vec![base.join("junk")], "", Duration::ZERO);
        let now = SystemTime::now() + Duration::from_secs(1);
        let found = scan(&c, now);
        assert_eq!(found.len(), 1);
        assert!(found[0].path.ends_with("a.tmp") && still_safe(&found[0], &c.roots));
        // تازه‌ها دست نمی‌خورند
        c.age = DAY;
        assert!(scan(&c, now).is_empty());
        // فایل بیرون از ریشه یا تغییرکرده رد می‌شود
        let outside = Item { path: keep.join("important.txt"), size: 1, modified: keep.join("important.txt").metadata().unwrap().modified().unwrap() };
        assert!(!still_safe(&outside, &c.roots));
        std::fs::write(junk.join("a.tmp"), "1234567").unwrap();
        assert!(!still_safe(&found[0], &c.roots));
        assert_eq!(clean(vec![(outside, c.roots.clone())], true), (0, 0, 1));
        assert!(keep.join("important.txt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
