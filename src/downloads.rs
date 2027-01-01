//! پنجره‌ی مدیر دانلود.
use crate::{
    engine::{self, Options, Part, Progress, Saved},
    shared::{self, Theme},
    icons, text,
    theme::human_size,
};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::{
    collections::VecDeque,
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
    /// تلاش دوباره‌ی خودکار بعد از خطا
    tries: u8,
    retry_at: Option<Instant>,
}

impl Item {
    fn new(url: String) -> Self {
        Item { url, target: Arc::default(), progress: Arc::default(), state: State::Queued, result: Arc::default(), mark: (Instant::now(), 0), speed: 0.0, tries: 0, retry_at: None }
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

/// خطایی که دوباره امتحان کردنش فایده‌ای ندارد
fn hopeless(error: &str) -> bool {
    error.contains("http status: 4") || error.contains("only http") || error.starts_with("proxy:") || error.contains("changed on the server")
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Active,
    Done,
    Stopped,
    Category(&'static str),
}

impl Filter {
    fn shows(self, state: &State, name: &str) -> bool {
        match self {
            Filter::All => true,
            Filter::Active => matches!(state, State::Running | State::Queued),
            Filter::Done => *state == State::Done,
            Filter::Stopped => matches!(state, State::Paused | State::Failed(_)),
            Filter::Category(c) => category(name) == c,
        }
    }
}

enum Act {
    Pause,
    Resume,
    Now,
    Restart,
    Open,
    Folder,
    Copy,
    Remove,
    DeleteFile,
}

const GOOD: Color32 = Color32::from_rgb(74, 222, 128);
const BAD: Color32 = Color32::from_rgb(248, 113, 113);
const SAMPLES: usize = 90;

impl Item {
    fn name(&self) -> String {
        self.target.lock().unwrap().as_ref().and_then(|p| p.file_name()).map_or_else(|| engine::name_from(&self.url, None), |n| n.to_string_lossy().into_owned())
    }
}

struct App {
    theme: Theme,
    config: Config,
    items: Vec<Item>,
    input: String,
    search: String,
    filter: Filter,
    settings: bool,
    note: String,
    saved: Instant,
    clipboard_seen: String,
    /// سرعت کل، برای نمودار پایین
    history: VecDeque<f32>,
    sampled: Instant,
}

pub const TITLE: &str = "FM Downloader";

pub fn run(urls: Vec<String>) -> eframe::Result {
    shared::run(TITLE, [980.0, 640.0], |ctx| {
        let list = shared::config_file("downloads.txt").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let mut app = App {
            theme: Theme::new(ctx),
            config: Config::load(),
            items: list.lines().filter_map(Item::decode).collect(),
            input: String::new(),
            search: String::new(),
            filter: Filter::All,
            settings: false,
            note: String::new(),
            saved: Instant::now(),
            clipboard_seen: String::new(),
            history: VecDeque::new(),
            sampled: Instant::now(),
        };
        for url in urls {
            app.add(&url);
        }
        Box::new(app)
    })
}

fn write(p: &egui::Painter, pos: Pos2, align: Align2, s: &str, size: f32, color: Color32) -> Rect {
    let galley = p.layout_job(text::job(s, size, color));
    let rect = align.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
    rect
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
                    Err(e) => {
                        if item.tries < 3 && !hopeless(&e) {
                            item.tries += 1;
                            item.retry_at = Some(Instant::now() + Duration::from_secs(5 * item.tries as u64));
                        }
                        State::Failed(e)
                    }
                };
                item.speed = 0.0;
                changed = true;
                if item.state == State::Done {
                    crate::island::report_download(100, &item.name());
                }
            }
            if item.retry_at.is_some_and(|t| Instant::now() >= t) {
                item.retry_at = None;
                if matches!(item.state, State::Failed(_)) {
                    item.state = State::Queued;
                }
            }
            let passed = item.mark.0.elapsed().as_secs_f64();
            if item.state == State::Running && passed >= 0.8 {
                let done = item.progress.done.load(Relaxed);
                item.speed = done.saturating_sub(item.mark.1) as f64 / passed;
                item.mark = (Instant::now(), done);
                // برای Island: حدود یک بار در ثانیه
                let total = item.progress.total.load(Relaxed);
                if total > 0 {
                    crate::island::report_download((done * 100 / total).min(99) as u8, &item.name());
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
        if self.sampled.elapsed() >= Duration::from_secs(1) {
            self.sampled = Instant::now();
            self.history.push_back(self.speed() as f32);
            while self.history.len() > SAMPLES {
                self.history.pop_front();
            }
        }
        if running > 0 || self.history.iter().any(|v| *v > 0.0) {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else if self.items.iter().any(|i| i.retry_at.is_some()) {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn speed(&self) -> f64 {
        self.items.iter().filter(|i| i.state == State::Running).map(|i| i.speed).sum()
    }

    fn pause(&mut self, i: usize) {
        let item = &mut self.items[i];
        item.progress.stop.store(true, Relaxed);
        item.retry_at = None;
        if item.state == State::Queued || matches!(item.state, State::Failed(_)) {
            item.state = State::Paused;
        }
    }

    fn resume(&mut self, i: usize) {
        let item = &mut self.items[i];
        if matches!(item.state, State::Paused | State::Failed(_)) {
            item.state = State::Queued;
            item.tries = 0;
            item.retry_at = None;
        }
    }

    fn act(&mut self, i: usize, act: Act, ctx: &egui::Context) {
        let target = self.items[i].target.lock().unwrap().clone();
        match act {
            Act::Pause => self.pause(i),
            Act::Resume => self.resume(i),
            // بدون توجه به سقف دانلود هم‌زمان
            Act::Now => {
                if self.items[i].state != State::Running && self.items[i].state != State::Done {
                    self.start(i, ctx);
                }
            }
            Act::Restart => {
                if self.items[i].state != State::Running {
                    let url = self.items[i].url.clone();
                    self.discard_part(i);
                    self.items[i] = Item::new(url);
                }
            }
            Act::Open => {
                if let Some(p) = &target
                    && let Err(e) = crate::sys::open(p)
                {
                    self.note = e.to_string();
                }
            }
            Act::Folder => {
                let dir = target.as_ref().and_then(|p| p.parent()).map_or_else(|| PathBuf::from(&self.config.folder), Path::to_path_buf);
                let _ = shared::launch(&[&dir.to_string_lossy()]);
            }
            Act::Copy => ctx.copy_text(self.items[i].url.clone()),
            Act::Remove => return self.remove(i),
            Act::DeleteFile => {
                // به سطل بازیافت، نه حذف دائمی
                if let Some(p) = &target
                    && p.exists()
                    && let Err(e) = trash::delete(p)
                {
                    self.note = e.to_string();
                    return;
                }
                return self.remove(i);
            }
        }
        self.persist();
    }

    fn discard_part(&self, i: usize) {
        let item = &self.items[i];
        if item.state != State::Done
            && let Some(t) = item.target.lock().unwrap().as_ref()
        {
            // فقط فایل نیمه‌کاره‌ی خود FM
            let _ = std::fs::remove_file(engine::part_file(t));
        }
    }

    fn remove(&mut self, i: usize) {
        self.items[i].progress.stop.store(true, Relaxed);
        self.discard_part(i);
        self.items.remove(i);
        self.persist();
    }

    fn card(&self, ui: &mut Ui, i: usize) -> Option<Act> {
        let pal = &self.theme.pal;
        let item = &self.items[i];
        let name = item.name();
        let (done, total) = (item.progress.done.load(Relaxed), item.progress.total.load(Relaxed));
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width() - 10.0, 78.0), Sense::click());
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        p.rect_filled(rect, 12.0, pal.card);
        if response.contains_pointer() {
            p.rect_stroke(rect, 12.0, Stroke::new(1.0, pal.accent.gamma_multiply(0.5)), StrokeKind::Inside);
        }
        let mut act = None;

        let ext = Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let (icon, color) = icons::for_file(&ext);
        let badge = Rect::from_center_size(rect.left_center() + vec2(34.0, 0.0), vec2(44.0, 44.0));
        p.rect_filled(badge, 11.0, color.gamma_multiply(0.16));
        icons::paint(&p, badge.shrink(11.0), icon, color);

        // دکمه‌ها از راست
        let mut right = rect.right() - 10.0;
        let mut button = |ui: &mut Ui, label: &str| {
            let galley = ui.painter().layout_job(text::job(label, 12.5, pal.text));
            let width = (galley.size().x + 20.0).max(32.0);
            let r = Rect::from_min_size(pos2(right - width, rect.top() + 10.0), vec2(width, 26.0));
            right -= width + 6.0;
            ui.put(r, egui::Button::new(text::job(label, 12.5, pal.text))).clicked()
        };
        if button(ui, "✖") {
            act = Some(Act::Remove);
        }
        match &item.state {
            State::Running | State::Queued => {
                if button(ui, self.theme.t("Pause", "توقف")) {
                    act = Some(Act::Pause);
                }
            }
            State::Paused | State::Failed(_) => {
                if button(ui, self.theme.t("Resume", "ادامه")) {
                    act = Some(Act::Resume);
                }
            }
            State::Done => {
                if button(ui, self.theme.t("Folder", "پوشه")) {
                    act = Some(Act::Folder);
                }
                if button(ui, self.theme.t("Open", "باز کردن")) {
                    act = Some(Act::Open);
                }
            }
        }

        let left = rect.left() + 68.0;
        let title_area = p.with_clip_rect(Rect::from_min_max(pos2(left, rect.top()), pos2(right - 4.0, rect.bottom())).intersect(p.clip_rect()));
        write(&title_area, pos2(left, rect.top() + 21.0), Align2::LEFT_CENTER, &name, 14.5, pal.text);

        // نوار تکه‌تکه: هر اتصال جای خودش را پر می‌کند
        let bar = Rect::from_min_max(pos2(left, rect.top() + 43.0), pos2(rect.right() - 12.0, rect.top() + 50.0));
        p.rect_filled(bar, 3.5, pal.hover);
        let fill = if item.state == State::Done { GOOD } else if matches!(item.state, State::Failed(_)) { BAD } else if item.state == State::Running { pal.accent } else { pal.dim };
        let parts = item.progress.state.lock().unwrap().parts.clone();
        if item.state == State::Done {
            p.rect_filled(bar, 3.5, fill);
        } else if total > 0 && !parts.is_empty() {
            for part in &parts {
                let x = |byte: u64| bar.left() + bar.width() * (byte as f64 / total as f64) as f32;
                p.rect_filled(Rect::from_min_max(pos2(x(part.start), bar.top()), pos2(x(part.start + part.done), bar.bottom())), 2.0, fill);
                if part.start > 0 {
                    p.vline(x(part.start), bar.y_range(), Stroke::new(1.5, pal.card));
                }
            }
        } else if total > 0 {
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * (done as f32 / total as f32).min(1.0), bar.height())), 3.5, fill);
        }

        let size = if total > 0 { format!("{} / {}", human_size(done), human_size(total)) } else { human_size(done) };
        let percent = (total > 0 && item.state != State::Done).then(|| format!("{:.0} %", done as f64 * 100.0 / total as f64));
        let status = match &item.state {
            State::Running if item.speed > 1.0 && total > done => {
                let left = ((total - done) as f64 / item.speed) as u64;
                let time = if left >= 3600 { format!("{}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60) } else { format!("{}:{:02}", left / 60, left % 60) };
                let active = parts.iter().filter(|p| p.start + p.done < p.end).count();
                format!("{size}   ·   {}/s   ·   {time} {}   ·   {active} {}", human_size(item.speed as u64), self.theme.t("left", "مانده"), self.theme.t("connections", "اتصال"))
            }
            State::Running => format!("{size}   ·   {}", self.theme.t("connecting…", "در حال اتصال…")),
            State::Queued => format!("{size}   ·   {}", self.theme.t("in queue", "در صف")),
            State::Paused => format!("{size}   ·   {}", self.theme.t("paused", "متوقف")),
            State::Done => format!("{size}   ·   {}", self.theme.t("done", "تمام شد")),
            State::Failed(e) => {
                let again = item.retry_at.map_or(String::new(), |t| format!("   ·   {} {}s", self.theme.t("retrying in", "تلاش دوباره تا"), t.saturating_duration_since(Instant::now()).as_secs() + 1));
                format!("{e}{again}")
            }
        };
        let color = if matches!(item.state, State::Failed(_)) { BAD } else { pal.dim };
        write(&p, pos2(left, rect.top() + 63.0), Align2::LEFT_CENTER, &status, 12.0, color);
        if let Some(percent) = percent {
            write(&p, pos2(rect.right() - 12.0, rect.top() + 63.0), Align2::RIGHT_CENTER, &percent, 12.5, pal.text);
        }

        if response.double_clicked() && item.state == State::Done {
            act = Some(Act::Open);
        }
        response.on_hover_text(&item.url).context_menu(|ui| {
            ui.set_min_width(200.0);
            let mut entry = |ui: &mut Ui, en: &'static str, fa: &'static str, a: Act| {
                if ui.button(self.theme.t(en, fa)).clicked() {
                    act = Some(a);
                    ui.close();
                }
            };
            match item.state {
                State::Done => {
                    entry(ui, "Open", "باز کردن", Act::Open);
                    entry(ui, "Show folder", "باز کردن پوشه", Act::Folder);
                }
                State::Running => entry(ui, "Pause", "توقف", Act::Pause),
                _ => {
                    entry(ui, "Start now", "همین حالا شروع کن", Act::Now);
                    entry(ui, "Show folder", "باز کردن پوشه", Act::Folder);
                }
            }
            entry(ui, "Copy link", "کپی لینک", Act::Copy);
            if item.state != State::Running {
                entry(ui, "Download again", "دوباره از اول", Act::Restart);
            }
            ui.separator();
            entry(ui, "Remove from list", "حذف از فهرست", Act::Remove);
            if item.state == State::Done {
                entry(ui, "Move file to Recycle Bin", "فایل به سطل بازیافت", Act::DeleteFile);
            }
        });
        act
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let names: Vec<(State, String)> = self.items.iter().map(|i| (i.state.clone(), i.name())).collect();
        let main = [(Filter::All, "All", "همه"), (Filter::Active, "Downloading", "در حال دانلود"), (Filter::Done, "Finished", "تمام‌شده"), (Filter::Stopped, "Stopped", "متوقف و خطادار")];
        let kinds = [(Filter::Category("Video"), "Video", "ویدیو"), (Filter::Category("Music"), "Music", "موسیقی"), (Filter::Category("Archives"), "Archives", "فشرده"), (Filter::Category("Programs"), "Programs", "برنامه‌ها"), (Filter::Category("Documents"), "Documents", "سندها")];
        ui.add_space(8.0);
        for (group, list) in [&main[..], &kinds[..]].into_iter().enumerate() {
            if group == 1 {
                ui.add_space(12.0);
                ui.add(egui::Label::new(text::job(self.theme.t("Types", "نوع"), 11.0, pal.dim)));
            }
            for &(filter, en, fa) in list {
                let count = names.iter().filter(|(s, n)| filter.shows(s, n)).count();
                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                let p = ui.painter();
                if self.filter == filter {
                    p.rect_filled(r, 8.0, pal.accent.gamma_multiply(0.22));
                } else if response.hovered() {
                    p.rect_filled(r, 8.0, pal.hover);
                }
                write(p, r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, self.theme.t(en, fa), 13.5, pal.text);
                if count > 0 {
                    write(p, r.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, &count.to_string(), 12.0, pal.dim);
                }
                if response.clicked() {
                    self.filter = filter;
                }
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let p = ui.painter().with_clip_rect(rect);
        let running = self.items.iter().filter(|i| i.state == State::Running).count();
        let speed = format!("↓ {}/s", human_size(self.speed() as u64));
        write(&p, rect.left_center() + vec2(4.0, -8.0), Align2::LEFT_CENTER, &speed, 16.0, pal.text);
        let info = format!("{running} {}{}", self.theme.t("active", "فعال"), if self.config.limit_kb > 0 { format!("   ·   {} {} KB/s", self.theme.t("limit", "محدودیت"), self.config.limit_kb) } else { String::new() });
        write(&p, rect.left_center() + vec2(4.0, 10.0), Align2::LEFT_CENTER, &info, 11.5, pal.dim);
        // نمودار سرعت
        let plot = Rect::from_min_max(pos2(rect.left() + 220.0, rect.top() + 5.0), rect.max - vec2(4.0, 5.0));
        let top = self.history.iter().fold(1.0f32, |a, b| a.max(*b));
        if self.history.len() > 1 && plot.width() > 40.0 {
            let step = plot.width() / (SAMPLES - 1) as f32;
            let skip = SAMPLES - self.history.len();
            let points: Vec<Pos2> = self.history.iter().enumerate().map(|(i, v)| pos2(plot.left() + (i + skip) as f32 * step, plot.bottom() - v / top * plot.height())).collect();
            p.line(points, Stroke::new(1.6, pal.accent));
        }
        p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, pal.line));
    }

    fn settings_panel(&mut self, ui: &mut Ui) {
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
            ui.add(egui::TextEdit::singleline(&mut self.config.proxy).hint_text("http://127.0.0.1:10809  |  socks5://127.0.0.1:10808").desired_width(360.0));
            ui.end_row();
        });
        ui.checkbox(&mut self.config.sort, self.theme.t("Sort into folders by type", "پوشه‌بندی بر اساس نوع"));
        ui.checkbox(&mut self.config.watch, self.theme.t("Suggest a copied link when this window gets focus", "پیشنهاد لینک کپی‌شده"));
        if before != (self.config.folder.clone(), self.config.proxy.clone(), self.config.connections, self.config.parallel, self.config.limit_kb, self.config.watch, self.config.sort) {
            self.config.save();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.theme.follow(&ctx);
        if self.config.watch {
            // فقط وقتی پنجره فعال می‌شود کلیپ‌بورد را نگاه می‌کنیم
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true))))
                && let Some(text) = crate::sysclip::read_text()
                && text != self.clipboard_seen
                && text.starts_with("http")
            {
                self.input = text.clone();
                self.clipboard_seen = text;
            }
        }
        for url in ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Paste(s) = e { Some(s.clone()) } else { None }).collect::<Vec<_>>()) {
            if ctx.memory(|m| m.focused().is_none()) {
                self.add(&url);
            }
        }
        self.tick(&ctx);

        egui::Panel::left("filters").resizable(false).exact_size(170.0).show(ui, |ui| self.sidebar(ui));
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
            ui.horizontal(|ui| {
                if ui.button(self.theme.t("Resume all", "ادامه‌ی همه")).clicked() {
                    (0..self.items.len()).for_each(|i| self.resume(i));
                    self.persist();
                }
                if ui.button(self.theme.t("Pause all", "توقف همه")).clicked() {
                    (0..self.items.len()).filter(|&i| self.items[i].state != State::Done).collect::<Vec<_>>().into_iter().for_each(|i| self.pause(i));
                    self.persist();
                }
                if ui.button(self.theme.t("Clear finished", "پاک کردن تمام‌شده‌ها")).on_hover_text(self.theme.t("Files stay on disk", "فایل‌ها می‌مانند")).clicked() {
                    self.items.retain(|i| i.state != State::Done);
                    self.persist();
                }
                let width = ui.available_width() - 4.0;
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(self.theme.t("Search", "جست‌وجو")).desired_width(width));
            });
            if self.settings {
                ui.add_space(4.0);
                self.settings_panel(ui);
            }
            if !self.note.is_empty() {
                ui.colored_label(BAD, &self.note);
            }
            ui.add_space(6.0);
        });
        egui::Panel::bottom("speed").show(ui, |ui| self.footer(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            let needle = self.search.to_lowercase();
            // تازه‌ترین بالا
            let shown: Vec<usize> = (0..self.items.len())
                .rev()
                .filter(|&i| {
                    let item = &self.items[i];
                    let name = item.name();
                    self.filter.shows(&item.state, &name) && (needle.is_empty() || name.to_lowercase().contains(&needle) || item.url.to_lowercase().contains(&needle))
                })
                .collect();
            if shown.is_empty() {
                ui.centered_and_justified(|ui| ui.colored_label(self.theme.pal.dim, self.theme.t("Nothing here yet", "اینجا چیزی نیست")));
                return;
            }
            let mut act = None;
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for i in shown {
                    ui.push_id(i, |ui| {
                        if let Some(a) = self.card(ui, i) {
                            act = Some((i, a));
                        }
                    });
                    ui.add_space(6.0);
                }
            });
            if let Some((i, a)) = act {
                self.act(i, a, &ctx);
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
