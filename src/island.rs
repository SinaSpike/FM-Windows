//! Island: نوار کوچک بالای صفحه برای ساعت، موسیقی، دانلود و باتری.
//! با ماوس باز می‌شود و هنگام رویداد تازه خودش کمی بزرگ می‌شود.
use crate::{
    icons::{self, Icon},
    shared::{self, Theme},
    sys, text, win,
};
use chrono::{Local, Timelike};
use eframe::egui::{self, Color32, Rect, Sense, Ui, pos2, vec2};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

pub const TITLE: &str = "FM Island";
const SIZE: egui::Vec2 = vec2(440.0, 150.0);
const STATUS: &str = "download.status";

/// دانلودر وضعیتش را این‌جا می‌نویسد: `درصد\tنام` (۱۰۰ یعنی تمام شد).
pub fn report_download(percent: u8, name: &str) {
    if let Some(file) = shared::config_file(STATUS) {
        let _ = shared::save_text(&file, &format!("{percent}\t{}", name.replace(['\t', '\n', '\r'], " ")));
    }
}

fn download() -> Option<(u8, String)> {
    let file = shared::config_file(STATUS)?;
    let age = SystemTime::now().duration_since(std::fs::metadata(&file).ok()?.modified().ok()?).unwrap_or_default();
    let text = std::fs::read_to_string(file).ok()?;
    let (percent, name) = text.split_once('\t')?;
    let percent: u8 = percent.parse().ok()?;
    // دانلودی که خبرش قدیمی است دیگر در جریان نیست
    (age < Duration::from_secs(if percent >= 100 { 6 } else { 4 })).then(|| (percent, name.to_owned()))
}

/// نام آهنگ از عنوان پنجره‌ی پخش‌کننده
fn track(windows: &[win::Win]) -> Option<String> {
    windows.iter().find_map(|w| {
        let exe = w.exe.file_stem()?.to_string_lossy().to_lowercase();
        if exe == "spotify" && w.title.contains(" - ") {
            return Some(w.title.clone());
        }
        w.title.split_once(" - YouTube").map(|(song, _)| song.to_owned())
    })
}

#[derive(Clone, Default, PartialEq)]
struct State {
    track: Option<String>,
    download: Option<(u8, String)>,
    battery: Option<(u8, bool)>,
    fullscreen: bool,
}

#[derive(Default)]
struct Shared {
    state: State,
    /// محدوده‌ی فعلی نوار روی صفحه، به پیکسل
    area: [f32; 4],
}

/// نخ سبکی که فقط وقتی چیزی عوض شد پنجره را بیدار می‌کند.
fn watch(ctx: egui::Context, shared: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || {
        let (mut last, mut tick, mut state) = (0u64, 0u32, State::default());
        loop {
            std::thread::sleep(Duration::from_millis(150));
            if tick % 7 == 0 {
                state = State { track: track(&win::windows()), download: download(), battery: win::battery(), fullscreen: win::fullscreen() };
            }
            tick = tick.wrapping_add(1);
            let Ok(mut s) = shared.lock() else { return };
            let [x0, y0, x1, y1] = s.area;
            let inside = win::cursor().is_some_and(|(x, y)| x >= x0 && x <= x1 && y >= y0 && y <= y1);
            let mut h = DefaultHasher::new();
            (inside, &state.track, &state.download, state.battery, state.fullscreen).hash(&mut h);
            Local::now().minute().hash(&mut h);
            let now = h.finish();
            s.state = state.clone();
            drop(s);
            if now != last {
                last = now;
                ctx.request_repaint();
            }
        }
    });
}

struct App {
    theme: Theme,
    shared: Arc<Mutex<Shared>>,
    previous: State,
    news: Option<(Instant, String)>,
    meter: sys::Meter,
    metered: Instant,
    styled: bool,
    placed: bool,
    shape: [i32; 5],
    open: bool,
    /// ۰ بسته، ۱ کاملاً باز
    progress: f32,
    ticked: Instant,
}

pub fn run() -> eframe::Result {
    if !win::single_instance("FM-Island-single") {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(TITLE).with_inner_size(SIZE).with_decorations(false).with_transparent(true).with_always_on_top().with_resizable(false).with_taskbar(false),
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| {
        let shared = Arc::new(Mutex::new(Shared::default()));
        watch(cc.egui_ctx.clone(), shared.clone());
        Ok(Box::new(App { theme: Theme::new(&cc.egui_ctx), shared, previous: State::default(), news: None, meter: sys::Meter::default(), metered: Instant::now() - Duration::from_secs(9), styled: false, placed: false, shape: [0; 5], open: false, progress: 0.0, ticked: Instant::now() }))
    }))
}

impl App {
    fn button(&self, ui: &mut Ui, center: egui::Pos2, icon: Icon, key: u16) {
        let rect = Rect::from_center_size(center, vec2(34.0, 34.0));
        let r = ui.interact(rect, ui.scope_id().with(key), Sense::click());
        if r.hovered() {
            ui.painter().circle_filled(center, 17.0, Color32::from_white_alpha(28));
        }
        icons::paint(ui.painter(), rect.shrink(8.0), icon, Color32::WHITE);
        if r.clicked() {
            win::tap(key);
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.theme.follow(&ctx);
        ctx.set_zoom_factor(1.0);
        let ppp = ctx.pixels_per_point();
        self.styled = win::style_dock(TITLE);
        if !self.placed {
            match ctx.input(|i| i.viewport().monitor_size) {
                Some(screen) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2((screen.x - SIZE.x) / 2.0, 0.0)));
                    self.placed = true;
                }
                None => ctx.request_repaint_after(Duration::from_millis(60)),
            }
        }
        let state = self.shared.lock().map(|s| s.state.clone()).unwrap_or_default();

        // رویداد تازه: چند ثانیه بزرگ‌تر
        let t = |en: &'static str, fa: &'static str| if self.theme.set.persian { fa } else { en };
        if let (Some((_, before)), Some((percent, plugged))) = (self.previous.battery, state.battery) {
            if before != plugged {
                self.news = Some((Instant::now(), format!("{} · {percent}%", if plugged { t("Charging", "در حال شارژ") } else { t("On battery", "روی باتری") })));
            }
        }
        if let Some((100, name)) = &state.download {
            if self.previous.download != state.download {
                self.news = Some((Instant::now(), format!("{} · {name}", t("Downloaded", "دانلود شد"))));
            }
        }
        self.previous = state.clone();
        if self.news.as_ref().is_some_and(|n| n.0.elapsed() > Duration::from_secs(4)) {
            self.news = None;
        }

        let top = ui.max_rect().top();
        let middle = ui.max_rect().center().x;
        let pointer = match (win::cursor(), win::client_origin(TITLE)) {
            (Some((x, y)), Some((ox, oy))) => Some(pos2((x - ox) / ppp, (y - oy) / ppp)),
            _ => ctx.input(|i| i.pointer.hover_pos()),
        };
        let small_width = if state.track.is_some() || state.download.is_some() || self.news.is_some() { 300.0 } else { 120.0 };
        let small = Rect::from_min_size(pos2(middle - small_width / 2.0, top), vec2(small_width, 30.0));
        let big = Rect::from_min_size(pos2(middle - 210.0, top), vec2(420.0, 140.0));
        let was_open = self.open;
        let open = !state.fullscreen && pointer.is_some_and(|p| if was_open { big.expand(6.0).contains(p) } else { small.contains(p) });
        self.open = open;
        // زمان واقعی از فریم قبل؛ فریم اول پس از بیکاری از نو شروع می‌شود
        let step = self.ticked.elapsed().as_secs_f32().min(1.0 / 30.0);
        self.ticked = Instant::now();
        let change = step / (self.theme.set.island_ms / 1000.0);
        self.progress = (self.progress + if open { change } else { -change }).clamp(0.0, 1.0);
        let moving = self.progress != if open { 1.0 } else { 0.0 };
        // نرم شروع و نرم تمام می‌شود
        let e = self.progress * self.progress * (3.0 - 2.0 * self.progress);
        let rect = small.lerp_towards(&big, e);
        // محتوای بسته اول محو می‌شود و محتوای باز در نیمه‌ی دوم پیدا می‌شود
        let expanded = e > 0.3;
        let fade = if expanded { ((e - 0.3) / 0.6).clamp(0.0, 1.0) } else { 1.0 - e / 0.3 };
        let radius = 16.0 + 8.0 * e;

        let black = Color32::from_rgb(12, 12, 14);
        let accent = self.theme.pal.accent;
        let white = Color32::WHITE;
        let grey = Color32::from_gray(160);
        let mut painter = ui.painter().with_clip_rect(rect);
        painter.set_opacity(fade);
        let now = Local::now();
        let clock = format!("{:02}:{:02}", now.hour(), now.minute());
        let line = |at: egui::Pos2, s: &str, size: f32, color: Color32, width: f32| {
            crate::ui::write(&painter, at, s, size, color, width);
        };
        if !state.fullscreen {
            let corner = egui::CornerRadius { nw: 0, ne: 0, sw: radius as u8, se: radius as u8 };
            ui.painter().rect_filled(rect, corner, black);
        }
        ui.set_clip_rect(rect);
        ui.set_opacity(fade);
        if state.fullscreen {
        } else if !expanded {
            let y = rect.center().y;
            let news = self.news.as_ref().map(|n| n.1.clone());
            let running = state.download.as_ref().filter(|d| d.0 < 100);
            if let Some(news) = news {
                line(pos2(rect.left() + 14.0, y), &news, 13.0, white, rect.width() - 28.0);
            } else if let Some((percent, name)) = running {
                icons::paint(&painter, Rect::from_center_size(pos2(rect.left() + 18.0, y), vec2(15.0, 15.0)), Icon::Download, accent);
                line(pos2(rect.left() + 32.0, y), &format!("{percent}%  {name}"), 13.0, white, rect.width() - 46.0);
            } else if let Some(song) = &state.track {
                icons::paint(&painter, Rect::from_center_size(pos2(rect.left() + 18.0, y), vec2(15.0, 15.0)), Icon::Music, accent);
                line(pos2(rect.left() + 32.0, y), song, 13.0, white, rect.width() - 46.0);
            } else {
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, &clock, egui::FontId::proportional(14.0), white);
            }
        } else {
            if self.metered.elapsed() >= Duration::from_millis(1500) {
                self.metered = Instant::now();
                self.meter.update();
            }
            let rect = big;
            let left = rect.left() + 18.0;
            painter.text(pos2(left, rect.top() + 20.0), egui::Align2::LEFT_CENTER, &clock, egui::FontId::proportional(18.0), white);
            let mut info = format!("CPU {}%   RAM {}%", self.meter.cpu, self.meter.memory);
            if let Some((percent, plugged)) = state.battery {
                info += &format!("   {} {percent}%", if plugged { "⚡" } else { "" });
            }
            painter.text(pos2(rect.right() - 18.0, rect.top() + 20.0), egui::Align2::RIGHT_CENTER, info, egui::FontId::proportional(12.0), grey);
            let title = state.track.clone().unwrap_or_else(|| t("Media controls", "کنترل پخش").to_owned());
            line(pos2(left, rect.top() + 52.0), &title, 14.0, white, rect.width() - 36.0);
            let y = rect.top() + 86.0;
            self.button(ui, pos2(left + 16.0, y), Icon::Back, 0xB1);
            self.button(ui, pos2(left + 58.0, y), Icon::Play, 0xB3);
            self.button(ui, pos2(left + 100.0, y), Icon::Forward, 0xB0);
            for (i, (label, key)) in [("−", 0xAEu16), (t("Mute", "بی‌صدا"), 0xAD), ("+", 0xAF)].into_iter().enumerate() {
                let r = Rect::from_min_size(pos2(rect.right() - 160.0 + i as f32 * 48.0, y - 14.0), vec2(44.0, 28.0));
                let response = ui.interact(r, ui.scope_id().with(key), Sense::click());
                painter.rect_filled(r, 8.0, Color32::from_white_alpha(if response.hovered() { 40 } else { 18 }));
                let mut job = text::job(label, 13.0, white);
                job.wrap = egui::text::TextWrapping::no_max_width();
                let galley = painter.layout_job(job);
                painter.galley(r.center() - galley.size() / 2.0, galley, white);
                if response.clicked() {
                    win::tap(key);
                }
            }
            match &state.download {
                Some((percent, name)) if *percent < 100 => {
                    line(pos2(left, rect.top() + 116.0), &format!("{percent}%  {name}"), 12.0, grey, rect.width() - 36.0);
                    let bar = Rect::from_min_size(pos2(left, rect.top() + 128.0), vec2(rect.width() - 36.0, 3.0));
                    painter.rect_filled(bar, 2.0, Color32::from_white_alpha(30));
                    painter.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * *percent as f32 / 100.0, 3.0)), 2.0, accent);
                }
                _ => line(pos2(left, rect.top() + 120.0), self.news.as_ref().map_or(t("No downloads running", "دانلودی در جریان نیست"), |n| n.1.as_str()), 12.0, grey, rect.width() - 36.0),
            }
        }

        // شکل پنجره: بقیه‌ی آن نه دیده می‌شود و نه کلیک می‌گیرد
        let shape = if state.fullscreen { [0, 0, 1, 1, 0] } else { [rect.left(), rect.top() - 16.0, rect.right(), rect.bottom(), radius].map(|v| (v * ppp).round() as i32) };
        if shape != self.shape && self.styled {
            win::set_shape(TITLE, &[shape]);
            self.shape = shape;
        }
        if let (Some((ox, oy)), Ok(mut s)) = (win::client_origin(TITLE), self.shared.lock()) {
            s.area = [ox + rect.left() * ppp, oy + rect.top() * ppp, ox + rect.right() * ppp, oy + rect.bottom() * ppp];
        }
        ctx.request_repaint_after(Duration::from_millis(if moving { 8 } else if open { 150 } else if self.news.is_some() { 500 } else { 5000 }));
    }
}
