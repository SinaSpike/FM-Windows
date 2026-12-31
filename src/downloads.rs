//! پنجره‌ی مدیر دانلود.
use crate::{
    engine::{self, Options, Part, Progress, Saved},
    shared::{self, Theme},
    theme::human_size,
};
use eframe::egui::{self, Color32, Ui};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering::Relaxed},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Queued,
    Running,
    Paused,
    Done,
    Failed(String),
}

struct Item {
    url: String,
    target: Arc<Mutex<Option<PathBuf>>>,
    progress: Arc<Progress>,
    state: State,
    result: Arc<Mutex<Option<Result<bool, String>>>>,
    /// برای سرعت: (زمان، بایت)
    mark: (Instant, u64),
    speed: f64,
}

impl Item {
    fn new(url: String) -> Self {
        Item { url, target: Arc::default(), progress: Arc::default(), state: State::Queued, result: Arc::default(), mark: (Instant::now(), 0), speed: 0.0 }
    }

    /// یک خط در downloads.txt
    fn encode(&self) -> String {
        let saved = self.progress.state.lock().unwrap().clone();
        let state = match &self.state {
            State::Done => "done",
            State::Failed(_) | State::Paused => "paused",
            _ => "queued",
        };
        let target = self.target.lock().unwrap().as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let parts: Vec<String> = saved.parts.iter().map(|p| format!("{}:{}:{}", p.start, p.end, p.done)).collect();
        [state, &self.url, &target, &saved.total.to_string(), &saved.tag.replace('\t', " "), &parts.join(",")].join("\t")
    }

    fn decode(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 6 {
            return None;
        }
        let mut item = Item::new(f[1].to_owned());
        item.state = match f[0] {
            "done" => State::Done,
            "queued" => State::Queued,
            _ => State::Paused,
        };
        *item.target.lock().unwrap() = (!f[2].is_empty()).then(|| f[2].into());
        let total = f[3].parse().unwrap_or(0);
        let parts: Vec<Part> = f[5]
            .split(',')
            .filter_map(|p| {
                let mut n = p.split(':').map(|v| v.parse::<u64>().ok());
                let part = Part { start: n.next()??, end: n.next()??, done: n.next()?? };
                (part.start <= part.end && part.end <= total && part.done <= part.end - part.start).then_some(part)
            })
            .collect();
        let done = if item.state == State::Done { total } else { parts.iter().map(|p| p.done).sum() };
        item.progress.total.store(total, Relaxed);
        item.progress.done.store(done, Relaxed);
        *item.progress.state.lock().unwrap() = Saved { total, tag: f[4].to_owned(), parts };
        Some(item)
    }
}

struct Config {
    folder: String,
    connections: u32,
    parallel: u32,
    limit_kb: u32,
    proxy: String,
    watch: bool,
    sort: bool,
}

impl Config {
    fn load() -> Self {
        let folder = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
        let mut c = Config { folder: folder.display().to_string(), connections: 8, parallel: 3, limit_kb: 0, proxy: String::new(), watch: false, sort: false };
        let text = shared::config_file("downloader.txt").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k {
                "folder" => c.folder = v.into(),
                "connections" => c.connections = v.parse().unwrap_or(8).clamp(1, 16),
                "parallel" => c.parallel = v.parse().unwrap_or(3).clamp(1, 8),
                "limit_kb" => c.limit_kb = v.parse().unwrap_or(0),
                "proxy" => c.proxy = v.into(),
                "watch" => c.watch = v == "true",
                "sort" => c.sort = v == "true",
                _ => {}
            }
        }
        c
    }

    fn save(&self) {
        if let Some(f) = shared::config_file("downloader.txt") {
            let text = format!("folder={}\nconnections={}\nparallel={}\nlimit_kb={}\nproxy={}\nwatch={}\nsort={}\n", self.folder, self.connections, self.parallel, self.limit_kb, self.proxy, self.watch, self.sort);
            let _ = shared::save_text(&f, &text);
        }
    }
}

fn category(name: &str) -> &'static str {
    let ext = Path::new(name).extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ext.as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "webm" => "Video",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" => "Music",
        "zip" | "7z" | "rar" | "tar" | "gz" | "iso" => "Archives",
        "exe" | "msi" | "apk" => "Programs",
        "pdf" | "doc" | "docx" | "xlsx" | "pptx" | "txt" | "epub" => "Documents",
        _ => "",
    }
}

struct App {
    theme: Theme,
    config: Config,
    items: Vec<Item>,
    input: String,
    settings: bool,
    note: String,
    saved: Instant,
    clipboard_seen: String,
}

pub const TITLE: &str = "FM Downloader";

pub fn run(urls: Vec<String>) -> eframe::Result {
    shared::run(TITLE, [860.0, 580.0], |ctx| {
        let list = shared::config_file("downloads.txt").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let mut app = App {
            theme: Theme::new(ctx),
            config: Config::load(),
            items: list.lines().filter_map(Item::decode).collect(),
            input: String::new(),
            settings: false,
            note: String::new(),
            saved: Instant::now(),
            clipboard_seen: String::new(),
        };
        for url in urls {
            app.add(&url);
        }
        Box::new(app)
    })
}

impl App {
    fn add(&mut self, text: &str) {
        let mut added = 0;
        for url in text.split_whitespace().filter(|u| u.starts_with("http://") || u.starts_with("https://")) {
            self.items.push(Item::new(url.to_owned()));
            added += 1;
        }
        self.note = if added == 0 { self.theme.t("No http(s) link found", "لینک http پیدا نشد").to_owned() } else { String::new() };
    }

    fn persist(&mut self) {
        self.saved = Instant::now();
        if let Some(f) = shared::config_file("downloads.txt") {
            let lines: Vec<String> = self.items.iter().map(Item::encode).collect();
            if let Err(e) = shared::save_text(&f, &lines.join("\n")) {
                self.note = e.to_string();
            }
        }
    }

    fn start(&mut self, i: usize, ctx: &egui::Context) {
        let item = &mut self.items[i];
        item.state = State::Running;
        item.progress.stop.store(false, Relaxed);
        item.mark = (Instant::now(), item.progress.done.load(Relaxed));
        let mut dir = PathBuf::from(&self.config.folder);
        if self.config.sort {
            dir.push(category(&engine::name_from(&item.url, None)));
        }
        let options = Options { connections: self.config.connections as usize, proxy: self.config.proxy.clone(), limit: self.config.limit_kb as u64 * 1024 };
        let (url, target, progress, result, ctx) = (item.url.clone(), item.target.clone(), item.progress.clone(), item.result.clone(), ctx.clone());
        thread::spawn(move || {
            let r = engine::download(&url, &dir, &target, &progress, &options);
            *result.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        for item in &mut self.items {
            if let Some(r) = item.result.lock().unwrap().take() {
                item.state = match r {
                    Ok(true) => State::Done,
                    Ok(false) => State::Paused,
                    Err(e) => State::Failed(e),
                };
                item.speed = 0.0;
                changed = true;
                if item.state == State::Done {
                    let name = item.target.lock().unwrap().as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                    crate::island::report_download(100, &name.unwrap_or_default());
                }
            }
            let passed = item.mark.0.elapsed().as_secs_f64();
            if item.state == State::Running && passed >= 0.8 {
                let done = item.progress.done.load(Relaxed);
                item.speed = done.saturating_sub(item.mark.1) as f64 / passed;
                item.mark = (Instant::now(), done);
                // برای Island: حدود یک بار در ثانیه
                let total = item.progress.total.load(Relaxed);
                let name = item.target.lock().unwrap().as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                if total > 0 {
                    crate::island::report_download((done * 100 / total).min(99) as u8, &name.unwrap_or_default());
                }
            }
        }
        let mut running = self.items.iter().filter(|i| i.state == State::Running).count();
        for i in 0..self.items.len() {
            if running >= self.config.parallel as usize {
                break;
            }
            if self.items[i].state == State::Queued {
                self.start(i, ctx);
                running += 1;
                changed = true;
            }
        }
        if changed || (running > 0 && self.saved.elapsed() > Duration::from_secs(2)) {
            self.persist();
        }
        if running > 0 {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn row(&mut self, ui: &mut Ui, i: usize) -> bool {
        let mut remove = false;
        let pal = self.theme.pal.clone();
        let t = &self.theme;
        let item = &mut self.items[i];
        let target = item.target.lock().unwrap().clone();
        let name = target.as_ref().and_then(|p| p.file_name()).map_or_else(|| engine::name_from(&item.url, None), |n| n.to_string_lossy().into_owned());
        let (done, total) = (item.progress.done.load(Relaxed), item.progress.total.load(Relaxed));
        egui::Frame::new().fill(pal.card).corner_radius(t.set.radius as u8).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("✖").on_hover_text(t.t("Remove from list (keeps finished file)", "حذف از فهرست (فایل تمام‌شده می‌ماند)")).clicked() {
                        remove = true;
                    }
                    match &item.state {
                        State::Running | State::Queued => {
                            if ui.button(t.t("Pause", "توقف")).clicked() {
                                item.progress.stop.store(true, Relaxed);
                                if item.state == State::Queued {
                                    item.state = State::Paused;
                                }
                            }
                        }
                        State::Paused | State::Failed(_) => {
                            if ui.button(t.t("Resume", "ادامه")).clicked() {
                                item.state = State::Queued;
                            }
                        }
                        State::Done => {
                            if let Some(p) = &target {
                                if ui.button(t.t("Folder", "پوشه")).clicked() {
                                    if let Some(dir) = p.parent() {
                                        let _ = shared::launch(&[&dir.to_string_lossy()]);
                                    }
                                }
                                if ui.button(t.t("Open", "باز کردن")).clicked() {
                                    let _ = crate::sys::open(p);
                                }
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        t.label(ui, &name, pal.text).on_hover_text(&item.url);
                    });
                });
            });
            let fraction = if item.state == State::Done { 1.0 } else if total > 0 { done as f32 / total as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(fraction).desired_height(6.0).fill(pal.accent));
            let size = if total > 0 { format!("{} / {}", human_size(done), human_size(total)) } else { human_size(done) };
            let status = match &item.state {
                State::Running if item.speed > 1.0 && total > done => {
                    let left = ((total - done) as f64 / item.speed) as u64;
                    format!("{size}   {}/s   {}:{:02}", human_size(item.speed as u64), left / 60, left % 60)
                }
                State::Running => format!("{size}   {}", t.t("connecting…", "در حال اتصال…")),
                State::Queued => format!("{size}   {}", t.t("in queue", "در صف")),
                State::Paused => format!("{size}   {}", t.t("paused", "متوقف")),
                State::Done => format!("{size}   {}", t.t("done", "تمام شد")),
                State::Failed(e) => format!("{size}   {e}"),
            };
            let color = if matches!(item.state, State::Failed(_)) { Color32::from_rgb(248, 113, 113) } else { pal.dim };
            t.label(ui, &status, color);
        });
        remove
    }

    fn remove(&mut self, i: usize) {
        let item = self.items.remove(i);
        item.progress.stop.store(true, Relaxed);
        if item.state != State::Done {
            if let Some(t) = item.target.lock().unwrap().as_ref() {
                // فقط فایل نیمه‌کاره‌ی خود FM
                let _ = std::fs::remove_file(engine::part_file(t));
            }
        }
        self.persist();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.theme.follow(&ctx);
        if self.config.watch {
            // فقط وقتی پنجره فعال می‌شود کلیپ‌بورد را نگاه می‌کنیم
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true)))) {
                if let Some(text) = crate::sysclip::read_text() {
                    if text != self.clipboard_seen && text.starts_with("http") {
                        self.input = text.clone();
                        self.clipboard_seen = text;
                    }
                }
            }
        }
        for url in ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Paste(s) = e { Some(s.clone()) } else { None }).collect::<Vec<_>>()) {
            if ctx.memory(|m| m.focused().is_none()) {
                self.add(&url);
            }
        }
        self.tick(&ctx);

        egui::Panel::top("add").show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let hint = self.theme.t("Paste one or more links, then Enter", "یک یا چند لینک بچسبان و Enter بزن");
                let width = ui.available_width() - 190.0;
                let field = ui.add(egui::TextEdit::singleline(&mut self.input).hint_text(hint).desired_width(width));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(self.theme.t("Download", "دانلود")).clicked() || enter {
                    let text = std::mem::take(&mut self.input);
                    self.add(&text);
                }
                ui.toggle_value(&mut self.settings, self.theme.t("Settings", "تنظیمات"));
            });
            if self.settings {
                let before = (self.config.folder.clone(), self.config.proxy.clone(), self.config.connections, self.config.parallel, self.config.limit_kb, self.config.watch, self.config.sort);
                egui::Grid::new("settings").num_columns(2).show(ui, |ui| {
                    ui.label(self.theme.t("Save to", "ذخیره در"));
                    ui.add(egui::TextEdit::singleline(&mut self.config.folder).desired_width(360.0));
                    ui.end_row();
                    ui.label(self.theme.t("Connections per file", "اتصال برای هر فایل"));
                    ui.add(egui::Slider::new(&mut self.config.connections, 1..=16));
                    ui.end_row();
                    ui.label(self.theme.t("Simultaneous downloads", "دانلود هم‌زمان"));
                    ui.add(egui::Slider::new(&mut self.config.parallel, 1..=8));
                    ui.end_row();
                    ui.label(self.theme.t("Speed limit, KB/s (0 = none)", "محدودیت سرعت KB/s"));
                    ui.add(egui::DragValue::new(&mut self.config.limit_kb).speed(10));
                    ui.end_row();
                    ui.label("Proxy");
                    ui.add(egui::TextEdit::singleline(&mut self.config.proxy).hint_text("http://127.0.0.1:8080  |  socks5://127.0.0.1:1080").desired_width(360.0));
                    ui.end_row();
                });
                ui.checkbox(&mut self.config.sort, self.theme.t("Sort into folders by type", "پوشه‌بندی بر اساس نوع"));
                ui.checkbox(&mut self.config.watch, self.theme.t("Suggest a copied link when this window gets focus", "پیشنهاد لینک کپی‌شده"));
                if before != (self.config.folder.clone(), self.config.proxy.clone(), self.config.connections, self.config.parallel, self.config.limit_kb, self.config.watch, self.config.sort) {
                    self.config.save();
                }
            }
            if !self.note.is_empty() {
                ui.colored_label(Color32::from_rgb(248, 113, 113), &self.note);
            }
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if self.items.is_empty() {
                ui.centered_and_justified(|ui| ui.colored_label(self.theme.pal.dim, self.theme.t("No downloads yet", "هنوز دانلودی نیست")));
                return;
            }
            let mut remove = None;
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for i in (0..self.items.len()).rev() {
                    ui.push_id(i, |ui| {
                        if self.row(ui, i) {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove {
                self.remove(i);
            }
        });
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        for i in &self.items {
            i.progress.stop.store(true, Relaxed);
        }
        // کمی صبر تا رشته‌ها بنویسند
        thread::sleep(Duration::from_millis(150));
        for i in &mut self.items {
            if i.state == State::Running {
                i.state = State::Queued;
            }
        }
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_roundtrip() {
        let mut item = Item::new("https://a/b.zip".into());
        item.state = State::Paused;
        *item.target.lock().unwrap() = Some("/x/b.zip".into());
        *item.progress.state.lock().unwrap() = Saved { total: 10, tag: "\"e\"".into(), parts: vec![Part { start: 0, end: 10, done: 4 }] };
        let back = Item::decode(&item.encode()).unwrap();
        assert_eq!((back.state.clone(), back.progress.done.load(Relaxed), back.encode()), (State::Paused, 4, item.encode()));
    }
}
