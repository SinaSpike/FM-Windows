//! Dock: جایگزین Taskbar ویندوز، با ظاهر کاملاً قابل تنظیم.
use crate::{
    audio, tray,
    sys,
    icons::{self, Icon},
    shared::{self, Theme},
    text,
    theme::jalali,
    win::{self, Win},
};
use chrono::{Datelike, Local, Timelike};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant}, hash::{DefaultHasher, Hash, Hasher}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{SystemTime, UNIX_EPOCH},
};

pub const TITLE: &str = "FM Dock";

macro_rules! config {
    (flags: $($f:ident = $fd:expr),*; numbers: $($n:ident = $nd:expr, $lo:expr, $hi:expr;)* | colors: $($c:ident = $cd:expr),*) => {
        #[derive(Clone, PartialEq)]
        pub struct Config {
            $(pub $f: bool,)*
            $(pub $n: f32,)*
            $(pub $c: [u8; 3],)*
            pub items: Vec<String>,
        }
        impl Default for Config {
            fn default() -> Self {
                Config { $($f: $fd,)* $($n: $nd,)* $($c: $cd,)* items: vec!["fm:files".to_owned()] }
            }
        }
        impl Config {
            pub fn parse(text: &str) -> Self {
                let mut c = Config::default();
                if text.is_empty() {
                    return c;
                }
                // نسخه‌ی قبلی ظاهر شلوغی داشت: فقط برنامه‌هایی که خود کاربر سنجاق کرده نگه داشته می‌شوند
                if !text.starts_with("version=2") && !text.starts_with("version=3") && !text.starts_with("version=4") {
                    c.items.extend(text.lines().filter_map(|l| l.strip_prefix("item=")).filter(|i| !i.starts_with("fm:") && *i != "|").map(str::to_owned));
                    return c;
                }
                c.items.clear();
                for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
                    match k {
                        $(stringify!($f) => c.$f = v == "true",)*
                        $(stringify!($n) => c.$n = v.parse::<f32>().ok().filter(|x| x.is_finite()).map_or($nd, |x| x.clamp($lo, $hi)),)*
                        $(stringify!($c) => if let Some(x) = u32::from_str_radix(v, 16).ok().filter(|_| v.len() == 6) {
                            c.$c = [(x >> 16) as u8, (x >> 8) as u8, x as u8];
                        },)*
                        "item" => c.items.push(v.to_owned()),
                        _ => {}
                    }
                }
                // نسخه‌ی ۲ به‌طور پیش‌فرض از لبه فاصله داشت
                if !text.starts_with("version=4") {
                    c.windows11();
                }
                c
            }
            pub fn serialize(&self) -> String {
                let mut out = String::from("version=4\n");
                $(out += &format!("{}={}\n", stringify!($f), self.$f);)*
                $(out += &format!("{}={}\n", stringify!($n), self.$n);)*
                $(out += &format!("{}={:02x}{:02x}{:02x}\n", stringify!($c), self.$c[0], self.$c[1], self.$c[2]);)*
                for i in &self.items {
                    out += &format!("item={i}\n");
                }
                out
            }
        }
    };
}

config!(
    flags: full_width = true, autohide = false, reserve = true, hide_taskbar = true, start_button = true,
        running = true, own_start = true, stats = false, clock = true, date = true, seconds = false, tray = true, tooltips = true, names = false,
        custom_colors = false, border = false, separators = false, extras_always = false, tray_icons = true;
    numbers: edge = 0.0, 0.0, 3.0; icon = 30.0, 24.0, 72.0; magnify = 1.12, 1.0, 2.0; spacing = 10.0, 0.0, 24.0;
        padding = 7.0, 2.0, 20.0; radius = 0.0, 0.0, 36.0; opacity = 0.96, 0.1, 1.0; margin = 0.0, 0.0, 40.0;
        align = 1.0, 0.0, 2.0; indicator = 1.0, 0.0, 2.0;
    | colors: background = [30, 30, 36], accent = [96, 165, 250], text = [236, 236, 241]
);

#[derive(Clone, Copy, PartialEq)]
enum Popup {
    Volume,
    Overflow,
}

/// پهنای دکمه‌ی فلشِ آیکون‌های کنار ساعت
const ICON_SLOT: f32 = 26.0;

#[derive(Clone)]
enum Kind {
    Start,
    Pinned(usize),
    Running,
    Separator,
}

#[derive(Clone)]
struct Item {
    kind: Kind,
    /// `fm:...` یا مسیر برنامه
    key: String,
    label: String,
    windows: Vec<Win>,
}

fn internal(key: &str) -> Option<(&'static str, &'static str, Icon)> {
    Some(match key {
        "fm:files" => ("Files", "فایل‌ها", Icon::Folder),
        "fm:downloads" => ("Downloads", "دانلودها", Icon::Download),
        "fm:tasks" => ("Task Manager", "مدیر وظیفه", Icon::Command),
        "fm:trash" => ("Recycle Bin", "سطل زباله", Icon::Trash),
        "fm:start" => ("Start", "شروع", Icon::Grid),
        _ => return None,
    })
}

fn own_title(key: &str) -> Option<&'static str> {
    match key {
        "fm:files" => Some("FM"),
        "fm:downloads" => Some("FM Downloader"),
        "fm:tasks" => Some("FM Task Manager"),
        _ => None,
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
}

pub(crate) fn stem(p: &str) -> String {
    Path::new(p).file_stem().map_or_else(|| p.to_owned(), |s| s.to_string_lossy().into_owned())
}

/// میانبرهای Start Menu برای افزودن راحت برنامه
pub(crate) fn start_menu() -> Vec<(String, PathBuf)> {
    let mut out = vec![];
    let mut dirs: Vec<PathBuf> = ["ProgramData", "APPDATA"].iter().filter_map(|v| std::env::var_os(v)).map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs")).collect();
    let mut budget = 3000;
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            budget -= 1;
            if budget == 0 {
                return out;
            }
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                out.push((stem(&path.to_string_lossy()), path));
            }
        }
    }
    out.sort_by_key(|a| a.0.to_lowercase());
    out
}

/// از مدیر فایل؛ Dock باز خودش تغییر فایل را می‌بیند.
pub fn pin_external(path: &Path) -> std::io::Result<()> {
    let Some(file) = shared::config_file("dock.txt") else { return Ok(()) };
    let mut c = Config::parse(&std::fs::read_to_string(&file).unwrap_or_default());
    let key = path.to_string_lossy().into_owned();
    if !c.items.contains(&key) && !key.contains(['\n', '\r']) {
        c.items.push(key);
        shared::save_text(&file, &c.serialize())?;
    }
    Ok(())
}

fn stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(shared::config_file("dock.txt")?).ok()?.modified().ok()
}

/// برنامه‌هایی که کاربر روی Taskbar ویندوز سنجاق کرده
fn taskbar_pins() -> Vec<String> {
    let Some(data) = std::env::var_os("APPDATA") else { return vec![] };
    let dir = PathBuf::from(data).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter(|p| !stem(&p.to_string_lossy()).eq_ignore_ascii_case("File Explorer"))
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

impl Config {
    /// ظاهر پیش‌فرض: مثل Taskbar ویندوز ۱۱. سنجاق‌ها دست نمی‌خورند.
    fn windows11(&mut self) {
        let mut items = std::mem::take(&mut self.items);
        if !items.iter().any(|i| i == "fm:files") {
            items.insert(0, "fm:files".into());
        }
        *self = Self { items, custom_colors: self.custom_colors, background: self.background, accent: self.accent, text: self.text, ..Self::default() };
    }

    /// تنظیمات ذخیره‌شده؛ بار اول برنامه‌های سنجاق‌شده‌ی Taskbar را هم می‌آورد.
    pub fn load() -> Self {
        let text = shared::config_file("dock.txt").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let mut config = Config::parse(&text);
        if !text.starts_with("version=") || text.starts_with("version=1") {
            for path in taskbar_pins() {
                if !config.items.contains(&path) {
                    config.items.push(path);
                }
            }
        }
        config
    }

    pub fn save(&self) {
        if let Some(file) = shared::config_file("dock.txt") {
            let _ = shared::save_text(&file, &self.serialize());
        }
    }
}

/// چیزی که نخ نگهبان با رابط کاربری رد و بدل می‌کند.
#[derive(Default)]
struct Watch {
    /// چیزی عوض شده و فهرست پنجره‌ها باید دوباره خوانده شود
    dirty: AtomicBool,
    /// وقتی Dock پنهان است: نوار لبه‌ی صفحه (پیکسل) که ماوس در آن برش می‌گرداند
    wake: Mutex<Option<[f32; 4]>>,
    seconds: AtomicBool,
}

/// به‌جای کشیدن دوباره‌ی Dock چند بار در ثانیه، فقط وقتی چیزی عوض شد بیدارش می‌کند.
fn watch_changes(ctx: egui::Context, watch: Arc<Watch>) {
    std::thread::spawn(move || {
        let (mut last, mut tick, mut near) = (0u64, 0u32, false);
        loop {
            let wake = watch.wake.lock().ok().and_then(|w| *w);
            std::thread::sleep(Duration::from_millis(if wake.is_some() { 80 } else { 250 }));
            tick = tick.wrapping_add(1);
            if let Some([x0, y0, x1, y1]) = wake {
                let inside = win::cursor().is_some_and(|(x, y)| x >= x0 && x <= x1 && y >= y0 && y <= y1);
                if inside && !near {
                    ctx.request_repaint();
                }
                near = inside;
                // فهرست پنجره‌ها لازم نیست به این تندی خوانده شود
                if tick % 6 != 0 {
                    continue;
                }
            } else if tick % 2 != 0 {
                continue;
            }
            let mut h = DefaultHasher::new();
            for w in win::windows() {
                (w.hwnd, &w.title, &w.exe).hash(&mut h);
            }
            let list = h.finish();
            let mut h = DefaultHasher::new();
            (list, win::foreground(), win::battery(), win::fullscreen()).hash(&mut h);
            win::taskbar_insets().map(f32::to_bits).hash(&mut h);
            (stamp(), shared::config_file("settings.txt").and_then(|f| std::fs::metadata(f).ok()?.modified().ok())).hash(&mut h);
            let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            (if watch.seconds.load(Relaxed) { time } else { time / 60 }).hash(&mut h);
            let now = h.finish();
            if now != last {
                last = now;
                watch.dirty.store(true, Relaxed);
                ctx.request_repaint();
            }
        }
    });
}

/// کدام بخش FM صاحب این پنجره است
fn own_key(title: &str) -> &'static str {
    match title {
        "FM Downloader" => "fm:downloads",
        "FM Task Manager" => "fm:tasks",
        _ => "fm:files",
    }
}

/// منوی جست‌وجو پردازش جداست تا Dock سبک بماند و آن بتواند صفحه‌کلید بگیرد.
fn open_search() {
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(child) = std::process::Command::new(exe).arg("--search").spawn() {
            sys::allow_foreground(child.id());
        }
    }
}

pub(crate) fn autostart(on: Option<bool>) -> bool {
    sys::autostart("FMDock", "--dock", on)
}

struct App {
    theme: Theme,
    c: Config,
    items: Vec<Item>,
    windows: Vec<Win>,
    polled: Instant,
    last_foreground: isize,
    icons: HashMap<String, Option<TextureHandle>>,
    targets: HashMap<String, Option<PathBuf>>,
    menu: Option<(usize, Pos2)>,
    menu_rect: Rect,
    /// آیکونی که ماوس رویش مانده و از کی
    hover: Option<(String, Instant)>,
    /// برنامه‌ای که پیش‌نمایشش باز است و آخرین باری که ماوس رویش بود
    preview: Option<(String, Instant)>,
    thumbs: HashMap<isize, isize>,
    shape: Vec<[i32; 5]>,
    settings: bool,
    search: String,
    apps: Vec<(String, PathBuf)>,
    autostart: bool,
    geometry: Rect,
    /// آخرین باری که جای پنجره فرستاده شد
    placed: Instant,
    near_since: Instant,
    styled: bool,
    appbar: bool,
    reserved: (u8, i32),
    taskbar_hidden: bool,
    watch: Arc<Watch>,
    meter: sys::Meter,
    metered: Instant,
    last_pointer: Option<Pos2>,
    battery: Option<(u8, bool)>,
    drag: Option<usize>,
    reordered: bool,
    /// ترتیب برنامه‌های باز (سنجاق‌نشده) تا جایشان عوض نشود
    order: Vec<String>,
    /// (بلندی، بی‌صدا)
    volume: Option<(f32, bool)>,
    popup: Option<Popup>,
    popup_rect: Rect,
    popup_close: Option<Instant>,
    outputs: Vec<audio::Device>,
    /// کادرهایی که بخش کنار ساعت بیرون از نوار کشیده
    floating: Vec<(Rect, f32)>,
    tray_textures: HashMap<u64, TextureHandle>,
    /// آخرین لبه‌ی بالای Dock که برای FM نوشته شده
    top_written: i32,
    /// آخرین نسخه‌ی dock.txt که دیده‌ایم
    stamp: Option<std::time::SystemTime>,
}

pub fn run() -> eframe::Result {
    if !win::single_instance("FM-Dock-single") {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([520.0, 72.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| {
        let ctx = &cc.egui_ctx;
        let config = Config::load();
        // اگر دفعه‌ی قبل ناگهانی بسته شده و Taskbar خودپنهان مانده، برگردد
        if !config.hide_taskbar && shared::config_file("taskbar.state").is_some_and(|f| f.exists()) {
            win::taskbar(true);
        }
        let watch = Arc::new(Watch::default());
        watch_changes(ctx.clone(), watch.clone());
        Ok(Box::new(App {
            watch,
            last_pointer: None,
            meter: sys::Meter::default(),
            metered: Instant::now() - Duration::from_secs(9),
            theme: Theme::new(ctx),
            c: config,
            items: vec![],
            windows: vec![],
            polled: Instant::now() - Duration::from_secs(9),
            last_foreground: 0,
            icons: HashMap::new(),
            targets: HashMap::new(),
            menu: None,
            menu_rect: Rect::NOTHING,
            hover: None,
            preview: None,
            thumbs: HashMap::new(),
            shape: vec![],
            settings: false,
            search: String::new(),
            apps: vec![],
            autostart: autostart(None),
            geometry: Rect::NOTHING,
            placed: Instant::now(),
            near_since: Instant::now(),
            styled: false,
            appbar: false,
            reserved: (9, 0),
            taskbar_hidden: false,
            battery: None,
            drag: None,
            reordered: false,
            order: vec![],
            volume: None,
            popup: None,
            popup_rect: Rect::NOTHING,
            popup_close: None,
            outputs: vec![],
            floating: vec![],
            tray_textures: HashMap::new(),
            top_written: -1,
            stamp: stamp(),
        }))
    }))
}

impl App {
    fn persist(&mut self) {
        if let Some(f) = shared::config_file("dock.txt") {
            let _ = shared::save_text(&f, &self.c.serialize());
        }
        self.stamp = stamp();
    }

    fn edge(&self) -> u8 {
        self.c.edge.round() as u8
    }

    fn vertical(&self) -> bool {
        self.edge() >= 2
    }

    fn colors(&self) -> (Color32, Color32, Color32) {
        let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        if self.c.custom_colors {
            (rgb(self.c.background), rgb(self.c.accent), rgb(self.c.text))
        } else {
            (self.theme.pal.side, self.theme.pal.accent, self.theme.pal.text)
        }
    }

    fn label(&self, key: &str) -> String {
        match internal(key) {
            Some((en, fa, _)) => self.theme.t(en, fa).to_owned(),
            None => stem(key),
        }
    }

    fn poll(&mut self) {
        let changed_outside = self.watch.dirty.swap(false, Relaxed);
        if !changed_outside && self.polled.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.polled = Instant::now();
        let changed = stamp();
        if changed != self.stamp {
            self.stamp = changed;
            if let Some(text) = shared::config_file("dock.txt").and_then(|f| std::fs::read_to_string(f).ok()) {
                self.c = Config::parse(&text);
            }
        }
        self.windows = win::windows();
        // ترتیب ثابت؛ وگرنه با هر جابه‌جایی فوکوس فهرست به هم می‌ریزد
        self.windows.sort_by_key(|w| w.hwnd);
        self.volume = audio::get();
        if self.popup == Some(Popup::Volume) {
            self.outputs = audio::devices();
        }
        self.battery = win::battery();
        let fg = win::foreground();
        if self.windows.iter().any(|w| w.hwnd == fg) {
            self.last_foreground = fg;
        }
    }

    fn target(&mut self, key: &str) -> Option<PathBuf> {
        self.targets
            .entry(key.to_owned())
            .or_insert_with(|| {
                if key.to_lowercase().ends_with(".lnk") {
                    std::fs::read(key).ok().and_then(|d| win::lnk_target(&d))
                } else {
                    Some(key.into())
                }
            })
            .clone()
    }

    fn rebuild(&mut self) {
        let mut items = vec![];
        if self.c.start_button && self.extras() {
            items.push(Item { kind: Kind::Start, key: "fm:start".into(), label: self.label("fm:start"), windows: vec![] });
        }
        let mut left: Vec<Win> = self.windows.clone();
        let own = std::env::current_exe().unwrap_or_default();
        // Island و جست‌وجو و خود Dock «برنامه‌ی باز» حساب نمی‌شوند
        let helpers = [TITLE, crate::island::TITLE, crate::search::TITLE, "Dock settings", "تنظیمات Dock"];
        left.retain(|w| !(same_file(&w.exe, &own) && helpers.contains(&w.title.as_str())));
        for (i, key) in self.c.items.clone().into_iter().enumerate() {
            if key == "|" {
                items.push(Item { kind: Kind::Separator, key, label: String::new(), windows: vec![] });
                continue;
            }
            let matches: Box<dyn Fn(&Win) -> bool> = match own_title(&key) {
                Some(title) => {
                    let own = own.clone();
                    Box::new(move |w: &Win| w.title == title && same_file(&w.exe, &own))
                }
                None => {
                    let target = self.target(&key);
                    Box::new(move |w: &Win| target.as_ref().is_some_and(|t| same_file(t, &w.exe)))
                }
            };
            let (windows, rest): (Vec<Win>, Vec<Win>) = left.into_iter().partition(|w| matches(w));
            left = rest;
            items.push(Item { kind: Kind::Pinned(i), label: self.label(&key), key, windows });
        }
        if self.c.running && !left.is_empty() {
            if self.c.separators {
                items.push(Item { kind: Kind::Separator, key: "|".into(), label: String::new(), windows: vec![] });
            }
            let first = items.len();
            let mut running: Vec<Item> = vec![];
            for w in left {
                // همه‌ی برنامه‌های Store یک میزبان مشترک دارند؛ هر کدام جدا و بدون سنجاق
                let hosted = w.exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("ApplicationFrameHost.exe"));
                let key = if same_file(&w.exe, &own) { own_key(&w.title).to_owned() } else if hosted { String::new() } else { w.exe.to_string_lossy().into_owned() };
                match running.iter_mut().find(|i| !key.is_empty() && i.key == key) {
                    Some(i) => i.windows.push(w),
                    None => {
                        let label = if internal(&key).is_some() { self.label(&key) } else if key.is_empty() { w.title.clone() } else { stem(&key) };
                        running.push(Item { kind: Kind::Running, key, label, windows: vec![w] });
                    }
                }
            }
            // هر برنامه همان جایی می‌ماند که بار اول آمده
            let ids: Vec<String> = running.iter().map(|i| if i.key.is_empty() { format!("#{}", i.windows[0].hwnd) } else { i.key.to_lowercase() }).collect();
            self.order.retain(|k| ids.contains(k));
            for id in &ids {
                if !self.order.contains(id) {
                    self.order.push(id.clone());
                }
            }
            let mut sorted: Vec<(usize, Item)> = ids.iter().map(|id| self.order.iter().position(|k| k == id).unwrap_or(0)).zip(running).collect();
            sorted.sort_by_key(|p| p.0);
            debug_assert_eq!(first, items.len());
            items.extend(sorted.into_iter().map(|p| p.1));
        }
        self.items = items;
    }

    fn texture(&mut self, ctx: &egui::Context, key: &str) -> Option<TextureHandle> {
        let stock = match key {
            "fm:trash" => Some(31),
            _ => None,
        };
        let logo = key == "fm:files";
        if key.is_empty() || (stock.is_none() && !logo && internal(key).is_some()) {
            return None;
        }
        if let Some(t) = self.icons.get(key) {
            return t.clone();
        }
        let image = match stock {
            _ if logo => image::load_from_memory(include_bytes!("../assets/fm.png")).ok().map(|i| {
                let i = i.resize(128, 128, image::imageops::FilterType::Lanczos3).to_rgba8();
                egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)
            }),
            Some(id) => win::stock_icon(id),
            None => {
                // آیکون خود برنامه تیزتر از آیکون میانبر است
                let target = self.target(key).filter(|t| t.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && t.exists());
                target.and_then(|t| win::icon(&t)).or_else(|| win::icon(Path::new(key)))
            }
        };
        let texture = image.map(|i| ctx.load_texture(key, i, egui::TextureOptions::LINEAR));
        self.icons.insert(key.to_owned(), texture.clone());
        texture
    }

    /// Start و ساعت و دکمه‌ها فقط وقتی Taskbar پنهان است لازم‌اند
    fn extras(&self) -> bool {
        self.c.hide_taskbar || self.c.extras_always
    }

    fn open(&mut self, key: &str) {
        win::allow_any_foreground();
        let _ = match key {
            "fm:files" => shared::launch(&[]),
            "fm:downloads" => shared::launch(&["--downloads"]),
            "fm:tasks" => shared::launch(&["--tasks"]),
            "fm:trash" => sys::open("shell:RecycleBinFolder"),
            "fm:start" => {
                if self.c.own_start {
                    open_search();
                } else {
                    win::win_key(None);
                }
                Ok(())
            }
            path => sys::open(path),
        };
    }

    fn click(&mut self, item: &Item) {
        if item.windows.is_empty() {
            self.open(&item.key);
            return;
        }
        // کلیک دوباره: پنجره‌ی بعدی، یا کوچک کردن تنها پنجره
        let front = win::foreground();
        match item.windows.iter().position(|w| w.hwnd == self.last_foreground) {
            Some(i) if front == self.last_foreground && item.windows.len() > 1 => {
                win::activate(item.windows[(i + 1) % item.windows.len()].hwnd)
            }
            Some(i) if front == self.last_foreground => {
                win::minimize(item.windows[i].hwnd);
                self.last_foreground = 0;
            }
            Some(i) => win::activate(item.windows[i].hwnd),
            None => win::activate(item.windows[0].hwnd),
        }
    }

    fn pin(&mut self, key: String) {
        if !key.is_empty() && !self.c.items.contains(&key) && !key.contains(['\n', '\r']) {
            self.c.items.push(key);
            self.persist();
        }
    }

    fn draw_icon(&mut self, ui: &mut Ui, rect: Rect, item: &Item) {
        let (bg, accent, fg) = self.colors();
        let p = ui.painter().clone();
        if let Some(t) = self.texture(ui.ctx(), &item.key) {
            p.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else if let Some((_, _, icon)) = internal(&item.key) {
            p.rect_filled(rect, rect.width() * 0.24, accent.gamma_multiply(0.85));
            let white = if accent.intensity() > 0.65 { bg } else { Color32::WHITE };
            icons::paint(&p, rect.shrink(rect.width() * 0.22), icon, white);
        } else {
            p.rect_filled(rect, rect.width() * 0.24, self.theme.pal.hover);
            let letter: String = item.label.chars().take(2).collect();
            p.text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(rect.width() * 0.4), fg);
        }
    }

    /// عرض بخش ساعت و آیکون‌های سیستم در راستای Dock
    fn tray_length(&self) -> f32 {
        if !self.extras() || (!self.c.tray && !self.c.clock) {
            return 0.0;
        }
        let small = if self.vertical() { 28.0 } else { 30.0 };
        let buttons = if self.c.tray { 5.0 * small + if self.battery.is_some() { 26.0 } else { 0.0 } } else { small };
        let buttons = buttons + if self.c.tray_icons { ICON_SLOT } else { 0.0 };
        let buttons = buttons + if self.c.stats { 58.0 } else { 0.0 };
        let clock = if !self.c.clock { 0.0 } else if self.vertical() { 40.0 } else if self.c.date { 92.0 } else { 62.0 };
        buttons + clock + 4.0
    }

    fn tray(&mut self, ui: &mut Ui, area: Rect) {
        let (_, accent, fg) = self.colors();
        let vertical = self.vertical();
        let mut at = if vertical { area.top() } else { area.left() };
        let mut slot = |len: f32| {
            let r = if vertical { Rect::from_min_size(pos2(area.left(), at), vec2(area.width(), len)) } else { Rect::from_min_size(pos2(at, area.top()), vec2(len, area.height())) };
            at += len;
            r
        };
        let button = |ui: &mut Ui, r: Rect, icon: Icon, hint: &str| {
            let response = ui.interact(r, ui.scope_id().with(hint), Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(r.shrink(2.0), 8.0, accent.gamma_multiply(0.25));
            }
            icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), icon, fg);
            response.clicked()
        };
        if self.c.stats {
            let r = slot(58.0);
            let response = ui.interact(r, ui.scope_id().with("stats"), Sense::click()).on_hover_text("Task Manager");
            if response.hovered() {
                ui.painter().rect_filled(r.shrink(2.0), 8.0, accent.gamma_multiply(0.25));
            }
            for (i, (name, value)) in [("CPU", self.meter.cpu), ("RAM", self.meter.memory)].into_iter().enumerate() {
                let line = format!("{name} {value}%");
                ui.painter().text(r.center() + vec2(0.0, i as f32 * 14.0 - 7.0), Align2::CENTER_CENTER, line, egui::FontId::proportional(11.0), fg);
            }
            if response.clicked() {
                let _ = shared::launch(&["--tasks"]);
            }
        }
        if self.c.tray {
            if button(ui, slot(30.0), Icon::Search, "search") {
                open_search();
            }
            if button(ui, slot(30.0), Icon::Sidebar, "quick") {
                win::win_key(Some(b'A'));
            }
            if button(ui, slot(30.0), Icon::Desktop, "desktop") {
                win::win_key(Some(b'D'));
            }
        }
        let overflow = self.c.tray_icons.then(|| slot(ICON_SLOT));
        let speaker = self.c.tray.then(|| slot(30.0));
        if button(ui, slot(30.0), Icon::Settings, "dock-settings") {
            self.open_settings();
        }
        if self.c.tray {
            if let Some((percent, plugged)) = self.battery {
                let r = slot(26.0);
                let body = Rect::from_center_size(r.center(), vec2(22.0, 11.0));
                ui.painter().rect_stroke(body, 2.0, Stroke::new(1.2, fg), StrokeKind::Inside);
                let mut level = body.shrink(2.5);
                level.set_width(level.width() * percent as f32 / 100.0);
                ui.painter().rect_filled(level, 1.0, if plugged { accent } else { fg });
                ui.interact(r, ui.scope_id().with("battery"), Sense::hover()).on_hover_text(format!("{percent}%"));
            }
        }
        if self.c.clock {
            let now = Local::now();
            let r = slot(if vertical { 40.0 } else if self.c.date { 92.0 } else { 62.0 });
            let time = if self.c.seconds { format!("{:02}:{:02}:{:02}", now.hour(), now.minute(), now.second()) } else { format!("{:02}:{:02}", now.hour(), now.minute()) };
            let (y, m, d) = if self.theme.set.jalali { jalali(now.year(), now.month(), now.day()) } else { (now.year(), now.month(), now.day()) };
            let date = if vertical { format!("{m}/{d}") } else { format!("{y}/{m:02}/{d:02}") };
            let size = if vertical { 12.0 } else { 14.0 };
            let offset = if self.c.date { 8.0 } else { 0.0 };
            ui.painter().text(r.center() - vec2(0.0, offset), Align2::CENTER_CENTER, time, FontId::proportional(size), fg);
            if self.c.date {
                ui.painter().text(r.center() + vec2(0.0, 9.0), Align2::CENTER_CENTER, date, FontId::proportional(11.0), fg.gamma_multiply(0.75));
            }
            if ui.interact(r, ui.scope_id().with("clock"), Sense::click()).clicked() {
                win::win_key(Some(b'N'));
            }
        }
        if let Some(r) = overflow {
            let response = ui.interact(r, ui.scope_id().with("overflow"), Sense::click());
            if response.hovered() || self.popup == Some(Popup::Overflow) {
                ui.painter().rect_filled(r.shrink(2.0), 6.0, accent.gamma_multiply(0.25));
            }
            let c = r.center();
            // فلش رو به سمتی است که کادر باز می‌شود؛ وقتی باز است برعکس
            let toward = match self.edge() { 1 => vec2(0.0, 1.0), 2 => vec2(1.0, 0.0), 3 => vec2(-1.0, 0.0), _ => vec2(0.0, -1.0) };
            let toward = if self.popup == Some(Popup::Overflow) { -toward } else { toward };
            let side = vec2(-toward.y, toward.x) * 5.0;
            ui.painter().line(vec![c + side - toward * 2.5, c + toward * 2.5, c - side - toward * 2.5], Stroke::new(1.5, fg));
            if response.clicked() {
                self.popup = (self.popup != Some(Popup::Overflow)).then_some(Popup::Overflow);
            }
        }
        if let Some(r) = speaker {
            self.speaker(ui, r);
        }
        self.popups(ui, overflow, speaker);
    }

    fn tray_icon(&mut self, ui: &mut Ui, r: Rect, icon: &tray::TrayIcon) {
        let (bg, accent, fg) = self.colors();
        let response = ui.interact(r, ui.scope_id().with(("tray", icon.window, icon.uid)), Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(r.shrink(2.0), 6.0, accent.gamma_multiply(0.25));
        }
        let Some(image) = &icon.image else { return };
        let texture = self.tray_textures.entry(icon.serial).or_insert_with(|| ui.ctx().load_texture(format!("tray{}", icon.serial), (**image).clone(), egui::TextureOptions::LINEAR));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture.id(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), uv, Color32::WHITE);
        if response.hovered() && !icon.tip.is_empty() {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("tray-tip")));
            let galley = painter.layout_job(text::job(&icon.tip, 12.0, fg));
            let full = ui.max_rect();
            let mut tip = Align2::CENTER_BOTTOM.anchor_size(r.center_top() - vec2(0.0, 10.0), galley.size() + vec2(14.0, 8.0));
            tip = tip.translate(vec2(-(tip.right() - full.right()).max(0.0), 0.0));
            painter.rect_filled(tip, 6.0, bg);
            painter.galley(tip.min + vec2(7.0, 4.0), galley, fg);
            self.floating.push((tip, 6.0));
        }
        if response.double_clicked() {
            tray::click(icon, false, true);
            self.popup = None;
        } else if response.clicked() {
            tray::click(icon, false, false);
            // کمی صبر می‌کنیم تا دوبار کلیک هم ممکن باشد
            self.popup_close = Some(Instant::now() + Duration::from_millis(450));
        } else if response.secondary_clicked() {
            tray::click(icon, true, false);
            // کادر نباید روی منوی برنامه بماند
            self.popup = None;
        }
    }

    /// دکمه‌ی صدا: کلیک برای لغزنده، چرخ ماوس برای کم و زیاد
    fn speaker(&mut self, ui: &mut Ui, r: Rect) {
        let (_, accent, fg) = self.colors();
        let response = ui.interact(r, ui.scope_id().with("volume"), Sense::click());
        if response.hovered() || self.popup == Some(Popup::Volume) {
            ui.painter().rect_filled(r.shrink(2.0), 8.0, accent.gamma_multiply(0.25));
        }
        if response.hovered() {
            let turned: f32 = ui.input(|i| i.events.iter().filter_map(|e| match e { egui::Event::MouseWheel { delta, .. } => Some(delta.y.signum()), _ => None }).sum());
            if turned != 0.0 && let Some((level, _)) = audio::get() {
                audio::set(level + turned * 0.04);
                audio::set_mute(false);
                self.volume = audio::get();
            }
        }
        let (level, mute) = self.volume.unwrap_or((0.0, true));
        let c = r.center();
        let stroke = Stroke::new(1.5, fg);
        let p = ui.painter();
        p.line(vec![c + vec2(-8.0, -3.0), c + vec2(-5.0, -3.0), c + vec2(-1.0, -7.0), c + vec2(-1.0, 7.0), c + vec2(-5.0, 3.0), c + vec2(-8.0, 3.0), c + vec2(-8.0, -3.0)], stroke);
        if mute || level <= 0.0 {
            p.line_segment([c + vec2(2.0, -3.0), c + vec2(8.0, 3.0)], stroke);
            p.line_segment([c + vec2(8.0, -3.0), c + vec2(2.0, 3.0)], stroke);
        } else {
            for (wave, needed) in [(3.0, 0.0), (6.0, 0.35), (9.0, 0.7)] {
                if level > needed {
                    p.line(vec![c + vec2(wave - 1.0, -wave * 0.7), c + vec2(wave + 0.5, 0.0), c + vec2(wave - 1.0, wave * 0.7)], stroke);
                }
            }
        }
        if response.clicked() {
            self.volume = audio::get();
            self.outputs = audio::devices();
            self.popup = (self.popup != Some(Popup::Volume)).then_some(Popup::Volume);
        }
    }

    fn popups(&mut self, ui: &mut Ui, overflow: Option<Rect>, speaker: Option<Rect>) {
        if let Some(at) = self.popup_close {
            if Instant::now() >= at {
                self.popup_close = None;
                self.popup = None;
            } else {
                ui.ctx().request_repaint_after(at - Instant::now());
            }
        }
        let Some(popup) = self.popup else {
            self.popup_close = None;
            self.popup_rect = Rect::NOTHING;
            return;
        };
        let anchor = match popup { Popup::Volume => speaker, Popup::Overflow => overflow };
        let Some(anchor) = anchor else {
            self.popup = None;
            return;
        };
        let (bg, accent, fg) = self.colors();
        let icons = if popup == Popup::Overflow { tray::icons() } else { vec![] };
        // پنجره‌ی Dock بالای نوار جای محدودی دارد
        let outputs: Vec<audio::Device> = self.outputs.iter().take(7).cloned().collect();
        let size = match popup {
            Popup::Volume => vec2(300.0, if outputs.is_empty() { 60.0 } else { 60.0 + 26.0 + outputs.len() as f32 * 30.0 + 6.0 }),
            Popup::Overflow if icons.is_empty() => vec2(260.0, 56.0),
            Popup::Overflow => vec2(5.0 * 40.0 + 12.0, icons.len().div_ceil(5).min(7) as f32 * 40.0 + 12.0),
        };
        let full = ui.max_rect();
        let mut card = match self.edge() {
            1 => Align2::CENTER_TOP.anchor_size(anchor.center_bottom() + vec2(0.0, 16.0), size),
            2 => Align2::LEFT_CENTER.anchor_size(anchor.right_center() + vec2(16.0, 0.0), size),
            3 => Align2::RIGHT_CENTER.anchor_size(anchor.left_center() - vec2(16.0, 0.0), size),
            _ => Align2::CENTER_BOTTOM.anchor_size(anchor.center_top() - vec2(0.0, 16.0), size),
        };
        card = card.translate(vec2((full.left() - card.left()).max(0.0) - (card.right() - full.right() + 8.0).max(0.0), 0.0));
        ui.painter().rect_filled(card, 10.0, bg);
        ui.painter().rect_stroke(card, 10.0, Stroke::new(1.0, fg.gamma_multiply(0.15)), StrokeKind::Inside);
        self.popup_rect = card;
        self.floating.push((card, 10.0));
        match popup {
            Popup::Volume => {
                if !outputs.is_empty() {
                    let top = card.top() + 60.0;
                    ui.painter().line_segment([pos2(card.left() + 10.0, top), pos2(card.right() - 10.0, top)], Stroke::new(1.0, fg.gamma_multiply(0.15)));
                    let title = ui.painter().layout_job(text::job(self.theme.t("Output device", "خروجی صدا"), 11.0, fg.gamma_multiply(0.7)));
                    ui.painter().galley(pos2(card.left() + 14.0, top + 6.0), title, fg);
                }
                for (n, device) in outputs.iter().enumerate() {
                    let row = Rect::from_min_size(card.min + vec2(6.0, 86.0 + n as f32 * 30.0), vec2(card.width() - 12.0, 30.0));
                    let response = ui.interact(row, ui.scope_id().with(("output", n)), Sense::click());
                    if response.hovered() || device.current {
                        ui.painter().rect_filled(row.shrink(1.0), 6.0, accent.gamma_multiply(if device.current { 0.3 } else { 0.14 }));
                    }
                    if device.current {
                        ui.painter().circle_filled(pos2(row.left() + 13.0, row.center().y), 3.5, accent);
                    }
                    let mut job = text::job(&device.name, 12.5, fg);
                    job.wrap.max_width = row.width() - 32.0;
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    let galley = ui.painter().layout_job(job);
                    ui.painter().galley(pos2(row.left() + 24.0, row.center().y - galley.size().y / 2.0), galley, fg);
                    if response.clicked() && !device.current {
                        audio::set_default(&device.id);
                        self.outputs = audio::devices();
                        self.volume = audio::get();
                    }
                }
                let (mut level, mute) = self.volume.unwrap_or((0.0, false));
                let head = Rect::from_min_size(card.min, vec2(card.width(), 60.0));
                let toggle = Rect::from_min_size(card.min + vec2(10.0, 15.0), vec2(48.0, 30.0));
                let response = ui.interact(toggle, ui.scope_id().with("mute"), Sense::click());
                ui.painter().rect_filled(toggle, 6.0, accent.gamma_multiply(if mute { 0.6 } else if response.hovered() { 0.3 } else { 0.12 }));
                let word = ui.painter().layout_job(text::job(self.theme.t("Mute", "قطع"), 13.0, fg));
                ui.painter().galley(toggle.center() - word.size() / 2.0, word, fg);
                if response.clicked() {
                    audio::set_mute(!mute);
                    self.volume = audio::get();
                }
                let track = Rect::from_min_max(head.min + vec2(72.0, 15.0), head.max - vec2(52.0, 15.0));
                let drag = ui.interact(track, ui.scope_id().with("level"), Sense::click_and_drag());
                if (drag.clicked() || drag.dragged()) && let Some(p) = drag.interact_pointer_pos() {
                    level = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
                    audio::set(level);
                    audio::set_mute(false);
                    self.volume = Some((level, false));
                }
                let line = Rect::from_center_size(track.center(), vec2(track.width(), 4.0));
                ui.painter().rect_filled(line, 2.0, fg.gamma_multiply(0.25));
                ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(line.width() * level, 4.0)), 2.0, accent);
                ui.painter().circle_filled(pos2(line.left() + line.width() * level, line.center().y), 8.0, accent);
                ui.painter().text(pos2(head.right() - 26.0, head.center().y), Align2::CENTER_CENTER, format!("{}", (level * 100.0).round()), FontId::proportional(14.0), fg);
            }
            Popup::Overflow => {
                if icons.is_empty() {
                    let hint = self.theme.t("No icons yet. Reopen the app once.", "آیکونی نیست؛ برنامه را یک بار ببندید و باز کنید.");
                    let mut job = text::job(hint, 12.0, fg);
                    job.wrap.max_width = card.width() - 16.0;
                    let galley = ui.painter().layout_job(job);
                    ui.painter().galley(card.center() - galley.size() / 2.0, galley, fg);
                }
                for (n, icon) in icons.iter().take(35).enumerate() {
                    let r = Rect::from_min_size(card.min + vec2(6.0 + (n % 5) as f32 * 40.0, 6.0 + (n / 5) as f32 * 40.0), vec2(40.0, 40.0));
                    self.tray_icon(ui, r, icon);
                }
            }
        }
        // کلیک بیرون از کادر آن را می‌بندد (کلیک روی برنامه‌ی دیگر به ما نمی‌رسد)
        let pointer = match (win::cursor(), win::client_origin(TITLE)) {
            (Some((x, y)), Some((ox, oy))) => Some(pos2((x - ox) / ui.ctx().pixels_per_point(), (y - oy) / ui.ctx().pixels_per_point())),
            _ => ui.input(|i| i.pointer.interact_pos()),
        };
        let outside = pointer.is_some_and(|p| !card.expand(8.0).contains(p) && !anchor.expand(4.0).contains(p));
        if outside && (win::mouse_down() || ui.input(|i| i.pointer.any_pressed())) {
            self.popup = None;
        }
    }

    fn open_settings(&mut self) {
        self.settings = true;
        if self.apps.is_empty() {
            self.apps = start_menu();
        }
    }

    fn context_menu(&mut self, ctx: &egui::Context, index: usize, at: Pos2) {
        let Some(item) = self.items.get(index).cloned() else {
            self.menu = None;
            return;
        };
        let mut close = false;
        let screen = ctx.content_rect();
        let area = egui::Area::new(egui::Id::unique("dock-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(at.x.min(screen.right() - 230.0).max(screen.left()), at.y))
            .pivot(match self.edge() { 0 => Align2::LEFT_BOTTOM, 1 => Align2::LEFT_TOP, 2 => Align2::LEFT_CENTER, _ => Align2::RIGHT_CENTER })
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(210.0);
                    for w in item.windows.iter().take(5) {
                        if ui.add(egui::Button::new(text::job(&w.title, 13.0, self.theme.pal.text)).truncate()).clicked() {
                            win::activate(w.hwnd);
                            close = true;
                        }
                    }
                    if !matches!(item.kind, Kind::Separator) && ui.button(self.theme.t("Open new", "باز کردن تازه")).clicked() {
                        self.open(&item.key);
                        close = true;
                    }
                    match item.kind {
                        Kind::Running => {
                            if ui.button(self.theme.t("Pin to Dock", "سنجاق به Dock")).clicked() {
                                self.pin(item.key.clone());
                                close = true;
                            }
                        }
                        Kind::Pinned(i) => {
                            ui.horizontal(|ui| {
                                if ui.button(self.theme.t("◀ Move", "◀ جلوتر")).clicked() && i > 0 {
                                    self.c.items.swap(i, i - 1);
                                    self.persist();
                                    close = true;
                                }
                                if ui.button(self.theme.t("Move ▶", "عقب‌تر ▶")).clicked() && i + 1 < self.c.items.len() {
                                    self.c.items.swap(i, i + 1);
                                    self.persist();
                                    close = true;
                                }
                            });
                            if ui.button(self.theme.t("Unpin", "برداشتن سنجاق")).clicked() {
                                self.c.items.remove(i);
                                self.persist();
                                close = true;
                            }
                        }
                        _ => {}
                    }
                    if !item.windows.is_empty() && ui.button(self.theme.t("Close window(s)", "بستن پنجره‌ها")).clicked() {
                        item.windows.iter().for_each(|w| win::close(w.hwnd));
                        close = true;
                    }
                    ui.separator();
                    let taskbar = if self.c.hide_taskbar { self.theme.t("Show Windows taskbar", "نمایش Taskbar ویندوز") } else { self.theme.t("Hide Windows taskbar", "پنهان کردن Taskbar ویندوز") };
                    if ui.button(taskbar).clicked() {
                        self.c.hide_taskbar = !self.c.hide_taskbar;
                        self.persist();
                        close = true;
                    }
                    if ui.button("Task Manager").clicked() {
                        self.open("fm:tasks");
                        close = true;
                    }
                    if ui.button(self.theme.t("Download manager", "مدیر دانلود")).clicked() {
                        self.open("fm:downloads");
                        close = true;
                    }
                    if ui.button(self.theme.t("Dock settings", "تنظیمات Dock")).clicked() {
                        self.open_settings();
                        close = true;
                    }
                });
            });
        self.menu_rect = area.response.rect;
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.menu = None;
        }
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        let fa = self.theme.set.persian;
        let t = |en: &'static str, f: &'static str| if fa { f } else { en };
        let before = self.c.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.heading(t("Position", "جایگاه"));
            ui.horizontal(|ui| {
                for (v, en, f) in [(0.0, "Bottom", "پایین"), (1.0, "Top", "بالا"), (2.0, "Left", "چپ"), (3.0, "Right", "راست")] {
                    ui.selectable_value(&mut self.c.edge, v, t(en, f));
                }
            });
            ui.horizontal(|ui| {
                ui.label(t("Align", "چینش"));
                for (v, en, f) in [(0.0, "Start", "ابتدا"), (1.0, "Center", "وسط"), (2.0, "End", "انتها")] {
                    ui.selectable_value(&mut self.c.align, v, t(en, f));
                }
            });
            ui.heading(t("Style presets", "سبک‌های آماده"));
            ui.horizontal_wrapped(|ui| {
                let c = &mut self.c;
                if ui.button("macOS").clicked() {
                    (c.edge, c.full_width, c.magnify, c.radius, c.margin, c.icon, c.opacity, c.align) = (0.0, false, 1.6, 20.0, 8.0, 48.0, 0.85, 1.0);
                }
                if ui.button("Windows 11").clicked() {
                    (c.edge, c.full_width, c.magnify, c.radius, c.margin, c.icon, c.opacity, c.align) = (0.0, true, 1.0, 0.0, 0.0, 32.0, 0.97, 1.0);
                }
                if ui.button("Windows 7").clicked() {
                    (c.edge, c.full_width, c.magnify, c.radius, c.margin, c.icon, c.opacity, c.align) = (0.0, true, 1.0, 0.0, 0.0, 34.0, 0.9, 0.0);
                }
                if ui.button("Ubuntu").clicked() {
                    (c.edge, c.full_width, c.magnify, c.radius, c.margin, c.icon, c.opacity, c.align) = (2.0, true, 1.0, 0.0, 0.0, 40.0, 0.9, 0.0);
                }
                if ui.button(t("Floating pill", "کپسول شناور")).clicked() {
                    (c.edge, c.full_width, c.magnify, c.radius, c.margin, c.icon, c.opacity, c.align) = (0.0, false, 1.3, 36.0, 16.0, 40.0, 0.8, 1.0);
                }
            });
            ui.heading(t("Size and shape", "اندازه و شکل"));
            for (value, range, en, f) in [
                (&mut self.c.icon, 24.0..=72.0, "Icon size", "اندازه‌ی آیکون"),
                (&mut self.c.magnify, 1.0..=2.0, "Magnification", "بزرگ‌نمایی زیر ماوس"),
                (&mut self.c.spacing, 0.0..=24.0, "Spacing", "فاصله"),
                (&mut self.c.padding, 2.0..=20.0, "Padding", "حاشیه‌ی داخلی"),
                (&mut self.c.radius, 0.0..=36.0, "Roundness", "گردی"),
                (&mut self.c.margin, 0.0..=40.0, "Distance from edge", "فاصله از لبه"),
                (&mut self.c.opacity, 0.1..=1.0, "Opacity", "شفافیت"),
            ] {
                ui.add(egui::Slider::new(value, range).text(t(en, f)));
            }
            ui.horizontal(|ui| {
                ui.label(t("Running mark", "نشانه‌ی برنامه‌ی باز"));
                for (v, n) in [(0.0, "●"), (1.0, "▬"), (2.0, "▢")] {
                    ui.selectable_value(&mut self.c.indicator, v, n);
                }
            });
            ui.heading(t("Colors", "رنگ‌ها"));
            ui.checkbox(&mut self.c.custom_colors, t("Own colors (otherwise follows the FM theme)", "رنگ‌های جدا (وگرنه همان تم FM)"));
            if self.c.custom_colors {
                for (color, en, f) in [(&mut self.c.background, "Background", "پس‌زمینه"), (&mut self.c.accent, "Accent", "رنگ اصلی"), (&mut self.c.text, "Text", "متن")] {
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(color);
                        ui.label(t(en, f));
                    });
                }
            }
            ui.heading(t("Behaviour", "رفتار"));
            for (value, en, f) in [
                (&mut self.c.full_width, "Full width", "تمام‌عرض"),
                (&mut self.c.autohide, "Auto-hide", "پنهان شدن خودکار"),
                (&mut self.c.reserve, "Keep maximized windows off the Dock", "پنجره‌ها زیر Dock نروند"),
                (&mut self.c.hide_taskbar, "Hide the Windows taskbar (tray icons are hidden too)", "پنهان کردن Taskbar ویندوز (آیکون‌های Tray هم پنهان می‌شوند)"),
                (&mut self.c.start_button, "Start button", "دکمه‌ی Start"),
                (&mut self.c.own_start, "Start opens FM search (off: Windows Start)", "دکمه‌ی Start منوی جست‌وجوی FM را باز کند"),
                (&mut self.c.stats, "CPU and memory use", "مصرف CPU و حافظه"),
                (&mut self.c.running, "Show open programs", "نمایش برنامه‌های باز"),
                (&mut self.c.tray, "Quick settings, desktop, battery", "تنظیمات سریع، دسکتاپ، باتری"),
                (&mut self.c.clock, "Clock", "ساعت"),
                (&mut self.c.date, "Date", "تاریخ"),
                (&mut self.c.seconds, "Seconds", "ثانیه"),
                (&mut self.c.tooltips, "Names on hover", "نام هنگام اشاره"),
                (&mut self.c.names, "Names under icons", "نام زیر آیکون‌ها"),
                (&mut self.c.border, "Border", "خط دور"),
                (&mut self.c.separators, "Separator before open programs", "جداکننده"),
                (&mut self.c.extras_always, "Show Start, clock and buttons even with the taskbar", "Start و ساعت و دکمه‌ها حتی کنار Taskbar"),
            ] {
                ui.checkbox(value, t(en, f));
            }
            if ui.checkbox(&mut self.autostart, t("Start the Dock with Windows", "اجرای Dock با روشن شدن ویندوز")).changed() {
                autostart(Some(self.autostart));
                self.autostart = autostart(None);
            }
            ui.heading(t("Add a program", "افزودن برنامه"));
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(t("Search Start menu, or paste a full path + Enter", "جست‌وجو در Start یا مسیر کامل + Enter")).desired_width(f32::INFINITY));
            if Path::new(self.search.trim_matches('"')).is_absolute() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let path = std::mem::take(&mut self.search);
                self.pin(path.trim_matches('"').to_owned());
            }
            if ui.button(t("Add separator", "افزودن جداکننده")).clicked() {
                self.c.items.push("|".into());
            }
            let needle = self.search.to_lowercase();
            let found: Vec<(String, PathBuf)> = self.apps.iter().filter(|a| !needle.is_empty() && a.0.to_lowercase().contains(&needle)).take(8).cloned().collect();
            for (name, path) in found {
                if ui.button(format!("➕ {name}")).clicked() {
                    self.pin(path.to_string_lossy().into_owned());
                }
            }
            ui.separator();
            if ui.button(t("Quit Dock (Windows taskbar comes back)", "خروج از Dock (Taskbar برمی‌گردد)")).clicked() {
                ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
        });
        if before != self.c {
            self.persist();
        }
    }

    /// Taskbar و فضای رزروشده را با تنظیمات هماهنگ می‌کند.
    fn system(&mut self, thickness_px: i32) {
        let first = !self.styled;
        self.styled = win::style_dock(TITLE);
        if first {
            if self.styled {
                // برداشتن قاب جای ناحیه‌ی رسم را عوض می‌کند
                self.geometry = Rect::NOTHING;
            }
        }
        if self.c.hide_taskbar != self.taskbar_hidden {
            self.taskbar_hidden = self.c.hide_taskbar;
            if self.taskbar_hidden {
                // نگهبان: اگر Dock کرش کند Taskbar برمی‌گردد
                let _ = shared::launch(&["--watch-dock", &std::process::id().to_string()]);
            }
            win::taskbar(!self.taskbar_hidden);
            self.reserved = (9, 0);
        } else if self.taskbar_hidden && self.polled.elapsed() < Duration::from_millis(30) {
            win::taskbar(false);
        }
        let want = if self.c.reserve && !self.c.autohide { (self.edge(), thickness_px) } else { (self.edge(), 0) };
        if self.styled && want != self.reserved {
            self.reserved = want;
            win::reserve(TITLE, want.0, want.1, &mut self.appbar);
        }
    }
}

/// اندازه‌ی کارت هر پنجره در پیش‌نمایش
const CARD: egui::Vec2 = egui::Vec2::new(216.0, 160.0);

impl App {
    /// کارت‌های پیش‌نمایش بالای آیکون؛ مستطیل کل کادر را برمی‌گرداند.
    fn preview_card(&mut self, ui: &mut Ui, item: &Item, anchor: Rect, ppp: f32) -> Rect {
        let (bg, accent, fg) = self.colors();
        let windows: Vec<Win> = item.windows.iter().take(5).cloned().collect();
        let full = ui.max_rect();
        let size = vec2(CARD.x * windows.len() as f32 + 8.0, CARD.y + 8.0);
        let (at, pivot) = match self.edge() {
            1 => (anchor.center_bottom() + vec2(0.0, 14.0), Align2::CENTER_TOP),
            2 => (anchor.right_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER),
            3 => (anchor.left_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER),
            _ => (anchor.center_top() - vec2(0.0, 14.0), Align2::CENTER_BOTTOM),
        };
        let mut card = pivot.anchor_size(at, size);
        card = card.translate(vec2((full.left() - card.left()).max(0.0) - (card.right() - full.right()).max(0.0), 0.0));
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("preview")));
        painter.rect_filled(card, 10.0, bg);
        let icon = self.texture(ui.ctx(), &item.key);
        let px = |v: f32| (v * ppp).round() as i32;
        let mut x = card.left() + 4.0;
        for w in &windows {
            let cell = Rect::from_min_size(pos2(x, card.top() + 4.0), CARD);
            x += CARD.x;
            let close = Rect::from_center_size(cell.right_top() + vec2(-16.0, 15.0), vec2(22.0, 22.0));
            let picture = Rect::from_min_max(cell.min + vec2(8.0, 32.0), cell.max - vec2(8.0, 8.0));
            let body = ui.interact(cell, ui.scope_id().with(("card", w.hwnd)), Sense::click());
            let cross = ui.interact(close, ui.scope_id().with(("close", w.hwnd)), Sense::click());
            if body.hovered() || cross.hovered() {
                painter.rect_filled(cell, 8.0, accent.gamma_multiply(0.18));
            }
            let title = painter.layout_job(text::job(&w.title, 13.0, fg));
            painter.with_clip_rect(Rect::from_min_max(cell.min, pos2(close.left() - 4.0, picture.top()))).galley(cell.min + vec2(10.0, 7.0), title, fg);
            if cross.hovered() {
                painter.rect_filled(close, 4.0, Color32::from_rgb(196, 43, 28));
            }
            icons::paint(&painter, close.shrink(5.0), Icon::Close, fg);
            // اگر تصویر زنده در دسترس نباشد آیکون برنامه دیده می‌شود
            if let Some(t) = &icon {
                painter.image(t.id(), Rect::from_center_size(picture.center(), vec2(48.0, 48.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            if !self.thumbs.contains_key(&w.hwnd) {
                if let Some(t) = win::thumbnail(TITLE, w.hwnd) {
                    self.thumbs.insert(w.hwnd, t);
                }
            }
            if let Some(t) = self.thumbs.get(&w.hwnd) {
                win::place_thumbnail(*t, [px(picture.left()), px(picture.top()), px(picture.right()), px(picture.bottom())]);
            }
            if cross.clicked() {
                win::close(w.hwnd);
                self.polled = Instant::now() - Duration::from_secs(9);
            } else if body.clicked() {
                win::activate(w.hwnd);
                self.preview = None;
            }
        }
        card
    }

    fn drop_thumbnails(&mut self, keep: &[isize]) {
        self.thumbs.retain(|window, t| {
            let stay = keep.contains(window);
            if !stay {
                win::remove_thumbnail(*t);
            }
            stay
        });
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
        self.poll();
        // آمار فقط وقتی روشن باشد خوانده می‌شود، هر دو ثانیه
        if self.c.stats && self.metered.elapsed() >= Duration::from_millis(1900) {
            self.metered = Instant::now();
            self.meter.update();
        }
        self.rebuild();
        for path in ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>()) {
            self.pin(path.to_string_lossy().into_owned());
        }

        let vertical = self.vertical();
        let edge = self.edge();
        let (base, gap, pad) = (self.c.icon, self.c.spacing, self.c.padding);
        let names = if self.c.names && !vertical { 14.0 } else { 0.0 };
        let thickness = base + pad * 2.0 + names + 4.0;
        let lengths: Vec<f32> = self.items.iter().map(|i| if matches!(i.kind, Kind::Separator) { 9.0 } else { base }).collect();
        let icons_length: f32 = lengths.iter().sum::<f32>() + gap * lengths.len().saturating_sub(1) as f32;
        if self.c.tray_icons && self.extras() {
            tray::start(ctx.clone());
        } else {
            tray::stop();
        }
        self.floating.clear();
        let tray = self.tray_length();
        let content = pad * 2.0 + icons_length + if tray > 0.0 { tray + gap } else { 0.0 };
        let grow = base * (self.c.magnify - 1.0);
        let margin = self.c.margin;

        let ppp = ctx.pixels_per_point();
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        if monitor.is_none() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let screen = monitor.unwrap_or(vec2(1366.0, 768.0));
        if self.placed.elapsed() < Duration::from_secs(5) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        // تا وقتی Taskbar ویندوز دیده می‌شود، Dock کنارش می‌نشیند نه رویش
        let [below, above, left, right] = if self.c.hide_taskbar { [0.0; 4] } else { win::taskbar_insets().map(|v| v / ppp) };
        let (length_from, length_cut, near_inset, far_inset) = match edge {
            1 => (left, left + right, above, 0.0),
            2 => (above, above + below, left, 0.0),
            3 => (above, above + below, 0.0, right),
            _ => (left, left + right, 0.0, below),
        };
        let screen_length = (if vertical { screen.y } else { screen.x }) - length_cut;
        let screen_across = (if vertical { screen.x } else { screen.y }) - far_inset;

        // پنجره اندازه‌ی ثابت دارد و با «شکل» بریده می‌شود، پس هنگام حرکت ماوس نمی‌پرد
        let room = if vertical { 5.0 * CARD.x.min(260.0) } else { 340.0 };
        let across = (margin + thickness + room).min(screen_across - near_inset);
        let near = if edge == 1 || edge == 2 { near_inset } else { screen_across - across };
        let want = if vertical { Rect::from_min_size(pos2(near, length_from), vec2(across, screen_length)) } else { Rect::from_min_size(pos2(length_from, near), vec2(screen_length, across)) };
        // اولِ کار (قبل از شناختن اندازه‌ی صفحه و برداشتن قاب) ویندوز ممکن است پنجره را
        // جای دیگری بگذارد؛ اگر جای واقعی با جای خواسته‌شده فرق داشت دوباره می‌فرستیم
        let drifted = self.placed.elapsed() > Duration::from_millis(400)
            && win::client_origin(TITLE).is_some_and(|(x, y)| (x - want.min.x * ppp).abs() > 2.0 || (y - want.min.y * ppp).abs() > 2.0);
        if want != self.geometry || drifted {
            self.geometry = want;
            self.placed = Instant::now();
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want.size()));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(want.min));
        }
        self.system(((thickness + margin * 2.0) * ppp) as i32);

        let full = ui.max_rect();
        let pointer = match (win::cursor(), win::client_origin(TITLE)) {
            (Some((x, y)), Some((ox, oy))) => Some(pos2((x - ox) / ppp, (y - oy) / ppp)),
            _ => ctx.input(|i| i.pointer.hover_pos()),
        };
        let along = |p: Pos2| if vertical { p.y } else { p.x };
        let rect_of = |from: f32, len: f32, cross: f32, size: f32| if vertical { Rect::from_min_size(pos2(cross, from), vec2(size, len)) } else { Rect::from_min_size(pos2(from, cross), vec2(len, size)) };
        let far = if edge == 1 || edge == 2 { margin } else { (if vertical { full.width() } else { full.height() }) - margin - thickness };
        let bar_length = if self.c.full_width { screen_length - 2.0 * margin } else { content.min(screen_length) };
        let bar_start = match self.c.align.round() as u8 {
            0 => margin,
            2 => screen_length - margin - bar_length,
            _ => (screen_length - bar_length) / 2.0,
        };
        let resting = rect_of(bar_start, bar_length, far, thickness);
        // لبه‌ی صفحه: جایی که Dock پنهان با ماوس برمی‌گردد
        let strip = rect_of(bar_start, bar_length, if edge == 1 || edge == 2 { 0.0 } else { far + thickness + margin - 3.0 }, 3.0);
        let was_hidden = self.c.autohide && self.near_since.elapsed() > Duration::from_millis(600);
        let on_bar = pointer.is_some_and(|p| if was_hidden { strip.expand(1.0).contains(p) } else { resting.expand(grow.max(margin)).contains(p) });
        if on_bar || self.menu.is_some() || self.preview.is_some() || self.popup.is_some() || self.settings {
            self.near_since = Instant::now();
        }
        let hidden = self.c.autohide && self.near_since.elapsed() > Duration::from_millis(600);
        let fullscreen = win::fullscreen();
        let hovering = on_bar && !hidden && !fullscreen;

        let (bg, accent, fg) = self.colors();
        let mut shapes: Vec<(Rect, f32)> = vec![];
        let mut card_windows = vec![];
        if hidden && !fullscreen {
            shapes.push((strip, 0.0));
            ui.painter().rect_filled(strip, 0.0, bg.gamma_multiply(0.4));
        } else if !fullscreen {
            // بزرگ‌نمایی مثل macOS بر اساس فاصله از ماوس
            let icons = content - if tray > 0.0 { tray + gap } else { 0.0 };
            // وسط‌چین بر پایه‌ی سنجاق‌ها: باز شدن برنامه‌ی تازه آن‌ها را تکان نمی‌دهد
            let fixed: f32 = self.items.iter().zip(&lengths).filter(|(i, _)| matches!(i.kind, Kind::Start | Kind::Pinned(_))).map(|(_, len)| len + gap).sum();
            let fixed = if fixed > 0.0 { fixed - gap + pad * 2.0 } else { icons };
            let lead = bar_start + if self.c.full_width && self.c.align.round() == 1.0 { ((bar_length - fixed) / 2.0).min(bar_length - content).max(0.0) } else if self.c.full_width && self.c.align.round() == 2.0 { bar_length - content } else { 0.0 } + pad;
            let mut at = lead;
            let sizes: Vec<f32> = lengths
                .iter()
                .map(|&len| {
                    let center = at + len / 2.0;
                    at += len + gap;
                    match pointer.filter(|_| hovering && self.menu.is_none() && len == base) {
                        Some(p) => {
                            let d = ((along(p) - center).abs() / (base * 2.0)).min(1.0);
                            base + grow * (1.0 - d * d).powi(2)
                        }
                        None => len,
                    }
                })
                .collect();
            let added: f32 = sizes.iter().zip(&lengths).map(|(a, b)| a - b).sum();
            let bar = if self.c.full_width { resting } else { rect_of(bar_start - added / 2.0, bar_length + added, far, thickness) };
            let painter = ui.painter().clone();
            painter.rect_filled(bar, self.c.radius, bg.gamma_multiply(self.c.opacity));
            if self.c.border {
                painter.rect_stroke(bar, self.c.radius, Stroke::new(1.0, fg.gamma_multiply(0.15)), StrokeKind::Inside);
            }
            shapes.push((bar, self.c.radius.min(thickness / 2.0)));
            if ui.interact(bar, ui.scope_id().with("bar"), Sense::click()).secondary_clicked() {
                self.open_settings();
            }

            let mut at = if self.c.full_width { lead } else { lead - added / 2.0 };
            let items = self.items.clone();
            let mut over: Option<(usize, Rect)> = None;
            let mut anchors: HashMap<String, (usize, Rect)> = HashMap::new();
            for (i, (item, size)) in items.iter().zip(sizes).enumerate() {
                let len = if matches!(item.kind, Kind::Separator) { 9.0 } else { size };
                // آیکون‌ها به لبه‌ی صفحه تکیه دارند و به سمت داخل بزرگ می‌شوند
                let cross = if edge == 1 || edge == 2 { far + pad + 2.0 } else { far + thickness - pad - 2.0 - names - size };
                let rect = rect_of(at, len, cross, size);
                at += len + gap;
                if matches!(item.kind, Kind::Separator) {
                    let c = rect.center();
                    let half = base * 0.36;
                    let line = if vertical { [c - vec2(half, 0.0), c + vec2(half, 0.0)] } else { [c - vec2(0.0, half), c + vec2(0.0, half)] };
                    painter.line_segment(line, Stroke::new(1.0, fg.gamma_multiply(0.25)));
                    continue;
                }
                shapes.push((rect, rect.width() * 0.22));
                anchors.insert(item.key.clone(), (i, rect));
                if pointer.is_some_and(|p| rect.expand(gap / 2.0).contains(p)) {
                    over = Some((i, rect));
                }
                let response = ui.interact(rect, ui.scope_id().with(("item", i)), Sense::click_and_drag());
                self.draw_icon(ui, rect, item);
                if !item.windows.is_empty() {
                    let active = item.windows.iter().any(|w| w.hwnd == self.last_foreground);
                    let color = if active { accent } else { fg.gamma_multiply(0.65) };
                    let off = pad / 2.0 + 1.0;
                    let edge_point = match edge { 1 => rect.center_top() - vec2(0.0, off), 2 => rect.left_center() - vec2(off, 0.0), 3 => rect.right_center() + vec2(off, 0.0), _ => rect.center_bottom() + vec2(0.0, off + names) };
                    // برنامه‌ی فعال خط کوتاه دارد، بقیه نقطه
                    let bar_mark = |w: f32| Rect::from_center_size(edge_point, if vertical { vec2(3.0, w) } else { vec2(w, 3.0) });
                    match self.c.indicator.round() as u8 {
                        1 => drop(painter.rect_filled(bar_mark(if active { base * 0.6 } else { base * 0.3 }), 2.0, color)),
                        2 => drop(painter.rect_stroke(rect.expand(2.0), rect.width() * 0.24, Stroke::new(1.5, color), StrokeKind::Outside)),
                        _ if active => drop(painter.rect_filled(bar_mark(14.0), 2.0, color)),
                        _ => drop(painter.circle_filled(edge_point, 2.0, color)),
                    }
                }
                if names > 0.0 {
                    let galley = painter.layout_job(text::job(&item.label, 10.0, fg));
                    let w = galley.size().x.min(len + gap);
                    let pos = pos2(rect.center().x - w / 2.0, rect.bottom() + 1.0);
                    painter.with_clip_rect(Rect::from_min_size(pos, vec2(w, names))).galley(pos, galley, fg);
                }
                // لرزش کوچک دست کلیک را «کشیدن» می‌کند؛ اگر چیزی جابه‌جا نشد همان کلیک است
                let slipped = response.drag_stopped_by(egui::PointerButton::Primary) && !self.reordered && pointer.is_some_and(|p| rect.expand(gap / 2.0).contains(p));
                if response.drag_started() {
                    self.reordered = false;
                }
                if response.clicked() || slipped {
                    self.menu = None;
                    self.preview = None;
                    self.hover = Some((item.key.clone(), Instant::now() + Duration::from_secs(1)));
                    self.click(item);
                }
                if response.middle_clicked() {
                    self.open(&item.key);
                }
                if response.secondary_clicked() {
                    let at = match edge {
                        1 => pos2(rect.left(), far + thickness + 4.0),
                        2 => pos2(far + thickness + 4.0, rect.center().y),
                        3 => pos2(far - 4.0, rect.center().y),
                        _ => pos2(rect.left(), far - 4.0),
                    };
                    self.preview = None;
                    self.menu_rect = Rect::NOTHING;
                    self.menu = Some((i, at));
                }
                // کشیدن برای جابه‌جا کردن سنجاق‌ها
                if let Kind::Pinned(from) = item.kind {
                    if response.drag_started() {
                        self.drag = Some(from);
                    }
                    if let (Some(dragged), Some(p)) = (self.drag, pointer) {
                        // فقط کشیدنِ عمدی جابه‌جا می‌کند
                        let meant = ctx.input(|i| i.pointer.press_origin().zip(i.pointer.latest_pos()).is_some_and(|(a, b)| a.distance(b) > base * 0.8));
                        if meant && dragged != from && rect.contains(p) && dragged < self.c.items.len() && from < self.c.items.len() {
                            let moved = self.c.items.remove(dragged);
                            self.c.items.insert(from, moved);
                            self.drag = Some(from);
                            self.reordered = true;
                        }
                    }
                }
            }
            if self.drag.is_some() && !ctx.input(|i| i.pointer.any_down()) {
                self.drag = None;
                self.persist();
            }
            if tray > 0.0 {
                let from = if vertical { bar.bottom() } else { bar.right() } - pad - tray;
                self.tray(ui, rect_of(from, tray, far + 4.0, thickness - 8.0));
            }

            // پیش‌نمایش: کمی ماندن روی آیکون باز و دور شدن می‌بندد
            let over_key = over.map(|(i, _)| items[i].key.clone());
            match (&over_key, &self.hover) {
                (Some(k), Some((h, _))) if k == h => {}
                (Some(k), _) => self.hover = Some((k.clone(), Instant::now())),
                (None, _) => self.hover = None,
            }
            if self.menu.is_none() && self.drag.is_none() {
                if let Some((k, since)) = &self.hover {
                    let running = anchors.get(k).is_some_and(|(i, _)| !items[*i].windows.is_empty());
                    let wait = if self.preview.is_some() { 80 } else { 450 };
                    if running && Instant::now().saturating_duration_since(*since) > Duration::from_millis(wait) {
                        self.preview = Some((k.clone(), Instant::now()));
                    }
                }
            }
            if let Some((key, seen)) = self.preview.clone() {
                match anchors.get(&key).filter(|(i, _)| !items[*i].windows.is_empty()) {
                    Some(&(i, rect)) => {
                        let card = self.preview_card(ui, &items[i], rect, ppp);
                        shapes.push((card, 10.0));
                        card_windows = items[i].windows.iter().take(5).map(|w| w.hwnd).collect();
                        // فاصله‌ی بین آیکون و کادر هم جزو محدوده است
                        // فقط خود کارت، آیکون و راه باریک بینشان (نه یک مستطیل بزرگ دور همه)
                        let between = Rect::from_two_pos(pos2(rect.left() - 12.0, rect.center().y), pos2(rect.right() + 12.0, card.center().y));
                        if pointer.is_some_and(|p| card.expand(4.0).contains(p) || rect.expand(4.0).contains(p) || (!vertical && between.contains(p)) || (vertical && card.union(rect).contains(p))) {
                            if let Some(preview) = &mut self.preview {
                                preview.1 = Instant::now();
                            }
                        } else if seen.elapsed() > Duration::from_millis(90) {
                            self.preview = None;
                        }
                    }
                    None => self.preview = None,
                }
            } else if let Some((i, rect)) = over.filter(|_| self.c.tooltips && self.menu.is_none()) {
                let (at, pivot) = match edge {
                    1 => (rect.center_bottom() + vec2(0.0, 10.0), Align2::CENTER_TOP),
                    2 => (rect.right_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER),
                    3 => (rect.left_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER),
                    _ => (rect.center_top() - vec2(0.0, 8.0), Align2::CENTER_BOTTOM),
                };
                let galley = painter.layout_job(text::job(&items[i].label, 13.0, fg));
                let tip = pivot.anchor_size(at, galley.size() + vec2(16.0, 8.0));
                let layer = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("tip")));
                layer.rect_filled(tip, 8.0, bg);
                layer.galley(tip.min + vec2(8.0, 4.0), galley, fg);
                shapes.push((tip, 8.0));
            }

            if let Some((i, at)) = self.menu {
                self.context_menu(&ctx, i, at);
                if self.menu_rect.is_positive() {
                    shapes.push((self.menu_rect.expand(1.0), 8.0));
                } else {
                    // هنوز اندازه‌ی منو معلوم نیست
                    shapes.push((full, 0.0));
                }
                // کلیک بیرون از Dock به ما نمی‌رسد، پس خود ماوس را نگاه می‌کنیم
                let outside = pointer.is_some_and(|p| self.menu_rect.is_positive() && !self.menu_rect.expand(4.0).contains(p));
                if outside && (win::mouse_down() || ctx.input(|i| i.pointer.primary_clicked())) {
                    self.menu = None;
                }
            }
        }
        self.drop_thumbnails(&card_windows);
        shapes.append(&mut self.floating);

        // FM با این عدد دکمه‌هایش را بالاتر از Dock نگه می‌دارد
        if edge == 0 {
            let top = match win::client_origin(TITLE) {
                Some((_, y)) if !self.c.autohide && !fullscreen => (y + resting.top() * ppp) as i32,
                _ => 0,
            };
            if top != self.top_written && self.placed.elapsed() > Duration::from_millis(500) {
                self.top_written = top;
                if let Some(f) = shared::config_file("dock.top") {
                    let _ = shared::save_text(&f, &top.to_string());
                }
            }
        }

        // شکل خالی یعنی ویندوز دیگر پنجره را رسم نمی‌کند و Dock برنمی‌گردد
        if shapes.is_empty() {
            shapes.push((Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)), 0.0));
        }
        let shape: Vec<[i32; 5]> = shapes.iter().map(|(r, radius)| [r.left(), r.top(), r.right(), r.bottom(), *radius].map(|v| (v * ppp).round() as i32)).collect();
        if shape != self.shape && self.styled {
            win::set_shape(TITLE, &shape);
            self.shape = shape;
        }

        if self.settings {
            let title = self.theme.t("Dock settings", "تنظیمات Dock").to_owned();
            let builder = egui::ViewportBuilder::default().with_title(title).with_inner_size([460.0, 640.0]).with_always_on_top();
            ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("dock-settings"), builder, |ui, _| {
                egui::CentralPanel::default().show(ui, |ui| self.settings_ui(ui));
                if ui.input(|i| i.viewport().close_requested()) {
                    self.settings = false;
                }
            });
        }

        // فقط هنگام حرکت ماوس روی Dock روان کشیده می‌شود؛ در بیکاری نخ نگهبان بیدارش می‌کند
        let moved = std::mem::replace(&mut self.last_pointer, pointer) != pointer;
        let next = if self.popup.is_some() {
            30
        } else if (hovering && moved) || self.drag.is_some() {
            16
        } else if hovering || self.menu.is_some() || self.preview.is_some() || self.settings {
            60
        } else if self.c.autohide && !hidden {
            120
        } else {
            2000
        };
        ctx.request_repaint_after(Duration::from_millis(next));
        self.watch.seconds.store(self.c.clock && self.c.seconds, Relaxed);
        if let Ok(mut wake) = self.watch.wake.lock() {
            *wake = match win::client_origin(TITLE) {
                Some((x, y)) if hidden && !fullscreen => Some([x + strip.left() * ppp, y + strip.top() * ppp - 2.0, x + strip.right() * ppp, y + strip.bottom() * ppp + 2.0]),
                _ => None,
            };
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Some(f) = shared::config_file("dock.top") {
            let _ = std::fs::remove_file(f);
        }
        self.drop_thumbnails(&[]);
        tray::stop();
        if self.appbar {
            win::reserve(TITLE, 0, 0, &mut self.appbar);
        }
        if self.taskbar_hidden {
            win::taskbar(true);
        }
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let mut c = Config { edge: 2.0, autohide: true, accent: [1, 2, 3], ..Default::default() };
        c.items = vec!["C:\\a=b\\x.exe".into(), "|".into()];
        assert!(Config::parse(&c.serialize()) == c);
        assert!(Config::parse("") == Config::default());
        let old = Config::parse("version=1\ntray=true\nitem=fm:trash\nitem=C:\\x.exe\n");
        assert_eq!(old.items, ["fm:files", "C:\\x.exe"]);
    }
}
