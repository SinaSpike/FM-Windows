//! صفحه‌ی تنظیمات (در تب): دسته‌ها، جست‌وجو و کارت‌ها.
use crate::{
    sys,
    Action, App,
    icons::{self, Icon},
    shared, text,
    theme::{COLOR_NAMES, PALETTES, Palette, Settings},
    ui::write,
    winshell::Change,
};
use eframe::egui::{self, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

fn label(ui: &mut Ui, s: &str) -> egui::Response {
    ui.label(text::job(s, ui.text_style_height(&egui::TextStyle::Body) * 0.8, Color32::PLACEHOLDER))
}

fn button(ui: &mut Ui, s: &str) -> bool {
    ui.button(text::job(s, 13.5, Color32::PLACEHOLDER)).clicked()
}

fn swatch(ui: &mut Ui, p: &Palette, selected: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(96.0, 66.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, p.bg);
    painter.rect_filled(Rect::from_min_size(rect.min, vec2(24.0, 44.0)), 8.0, p.side);
    for (n, color) in [p.accent, p.text, p.dim].into_iter().enumerate() {
        let y = rect.top() + 9.0 + n as f32 * 11.0;
        painter.rect_filled(Rect::from_min_size(pos2(rect.left() + 32.0, y), vec2(46.0 - n as f32 * 8.0, 5.0)), 2.0, color);
    }
    painter.rect_filled(Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 9.0), vec2(12.0, 9.0)), 2.0, p.folder);
    let mut job = text::job(&p.name, 11.0, p.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(90.0);
    let galley = painter.layout_job(job);
    painter.galley(pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 18.0), galley, p.text);
    let edge = if selected { Stroke::new(2.5, p.accent) } else { Stroke::new(1.0, p.line) };
    painter.rect_stroke(rect, 8.0, edge, StrokeKind::Inside);
    r.clicked()
}

/// فونت‌های موجود روی این ویندوز
fn fonts() -> Vec<(&'static str, &'static str)> {
    let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    [
        ("Segoe UI", "segoeui.ttf"), ("Segoe UI Semibold", "seguisb.ttf"), ("Tahoma", "tahoma.ttf"), ("Arial", "arial.ttf"),
        ("Calibri", "calibri.ttf"), ("Verdana", "verdana.ttf"), ("Consolas", "consola.ttf"), ("Trebuchet", "trebuc.ttf"),
        ("Times New Roman", "times.ttf"), ("Vazirmatn", "Vazirmatn-Regular.ttf"),
    ]
    .into_iter()
    .filter(|f| dir.join(f.1).exists())
    .collect()
}

const CATEGORIES: [(Icon, &str, &str); 10] = [
    (Icon::Home, "Overview", "نمای کلی"), (Icon::Settings, "General", "عمومی"), (Icon::Palette, "Appearance", "ظاهر"),
    (Icon::Tab, "Tabs", "تب‌ها"), (Icon::Folder, "Files", "فایل‌ها"), (Icon::Keyboard, "Keyboard and mouse", "صفحه‌کلید و ماوس"),
    (Icon::Search, "Search", "جست‌وجو"), (Icon::Desktop, "Dock and add-ons", "Dock و افزونه‌ها"), (Icon::Wrench, "Advanced", "پیشرفته"),
    (Icon::Info, "About", "درباره"),
];

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Toggle(&'static str),
    Slider(&'static str, f32),
    /// کنترلی که در `custom` رسم می‌شود
    Custom(&'static str),
}

struct Item {
    page: usize,
    icon: Icon,
    title: (&'static str, &'static str),
    about: (&'static str, &'static str),
    control: Control,
}

macro_rules! items {
    ($(($page:expr, $icon:ident, $en:expr, $fa:expr, $den:expr, $dfa:expr, $control:expr)),* $(,)?) => {
        &[$(Item { page: $page, icon: Icon::$icon, title: ($en, $fa), about: ($den, $dfa), control: $control }),*]
    };
}

use Control::{Custom, Slider, Toggle};

const ITEMS: &[Item] = items![
    (1, App, "How FM runs", "FM چطور اجرا شود", "Only for your Windows account, and reversible at any time.", "فقط برای حساب کاربری شما و هر وقت بخواهید برمی‌گردد.", Custom("mode")),
    (1, Info, "Language", "زبان", "Show the interface in Persian.", "نمایش برنامه به فارسی.", Toggle("persian")),
    (1, Info, "Jalali dates", "تاریخ شمسی", "Show file dates in the Persian calendar.", "تاریخ فایل‌ها با تقویم شمسی.", Toggle("jalali")),
    (1, Maximize, "Custom title bar", "نوار عنوان اختصاصی", "Tabs sit at the top of the window. Turn off to use the Windows title bar.", "تب‌ها بالای پنجره‌اند. خاموش: نوار عنوان خود ویندوز.", Toggle("titlebar")),
    (1, Sidebar, "Sidebar", "نوار کناری", "Pinned folders, tags, drives and more.", "سنجاق‌ها، تگ‌ها، درایوها و بقیه.", Toggle("sidebar")),
    (1, Sidebar, "Sidebar on the right", "نوار کناری سمت راست", "", "", Toggle("sidebar_right")),
    (1, Command, "Command bar", "نوار فرمان", "New, cut, copy, sort, view and filter above the files.", "تازه، برش، کپی، مرتب‌سازی، نما و فیلتر بالای فایل‌ها.", Toggle("commandbar")),
    (1, List, "Status bar", "نوار وضعیت", "Item count, selection and running operations.", "تعداد موارد، انتخاب و کارهای در حال انجام.", Toggle("statusbar")),
    (1, Preview, "Preview pane", "پنل پیش‌نمایش", "Space shows or hides it.", "با Space باز و بسته می‌شود.", Toggle("preview")),
    (2, Palette, "Theme", "تم", "24 ready themes; edit any colour, or import and share your own.", "۲۴ تم آماده؛ هر رنگی را تغییر دهید یا تم خودتان را بسازید.", Custom("themes")),
    (2, Edit, "Colours", "رنگ‌ها", "Changing a ready theme makes your own copy.", "تغییر تم آماده یک نسخه‌ی شخصی می‌سازد.", Custom("colors")),
    (2, Grid, "Style", "سبک", "Density and corner style in one click.", "فشردگی و گردی با یک کلیک.", Custom("presets")),
    (2, Doc, "Font", "فونت", "Fonts installed on this computer.", "فونت‌های نصب‌شده روی این رایانه.", Custom("font")),
    (2, Doc, "Text size", "اندازه‌ی متن", "", "", Slider("font", 1.0)),
    (2, List, "Row height", "ارتفاع ردیف", "", "", Slider("row", 1.0)),
    (2, Image, "Icon size", "اندازه‌ی آیکون", "", "", Slider("icon", 1.0)),
    (2, Edit, "Icon line weight", "ضخامت آیکون", "", "", Slider("stroke", 0.1)),
    (2, Maximize, "Roundness", "گردی گوشه‌ها", "", "", Slider("radius", 1.0)),
    (2, Menu, "Spacing", "فاصله‌ها", "", "", Slider("gap", 1.0)),
    (2, Grid, "Grid tile size", "اندازه‌ی کاشی", "", "", Slider("tile", 2.0)),
    (2, Search, "Zoom", "بزرگ‌نمایی", "Scales the whole interface.", "همه‌چیز را بزرگ یا کوچک می‌کند.", Custom("zoom")),
    (2, Image, "Wallpaper", "عکس پس‌زمینه", "Path of a picture to show behind the window.", "مسیر عکسی که پشت پنجره دیده شود.", Custom("wallpaper")),
    (2, Image, "Wallpaper strength", "پررنگی پس‌زمینه", "", "", Slider("wall_opacity", 0.05)),
    (2, Preview, "Panel opacity", "کدری پنل‌ها", "Used when there is a wallpaper.", "وقتی عکس پس‌زمینه دارید.", Slider("panel_opacity", 0.05)),
    (2, Image, "Windows icons", "آیکون‌های ویندوز", "Folders and files look as they do in Windows.", "پوشه‌ها و فایل‌ها مثل خود ویندوز دیده می‌شوند.", Toggle("system_icons")),
    (2, Folder, "Outline folder icons", "آیکون پوشه‌ی خطی", "", "", Toggle("outline_icons")),
    (2, Split, "Borders around panes and tiles", "کادر دور پنل و کاشی", "", "", Toggle("borders")),
    (2, List, "Striped rows", "ردیف‌های راه‌راه", "", "", Toggle("stripes")),
    (2, Play, "Animations", "انیمیشن‌ها", "", "", Toggle("animations")),
    (3, Tab, "Restore tabs on start", "بازیابی تب‌ها هنگام شروع", "Open the folders that were open last time.", "پوشه‌هایی که دفعه‌ی قبل باز بودند.", Toggle("restore")),
    (4, Preview, "Hidden files", "فایل‌های مخفی", "Ctrl+H", "Ctrl+H", Toggle("hidden")),
    (4, File, "File extensions", "پسوند فایل‌ها", "", "", Toggle("extensions")),
    (4, Trash, "Ask before deleting", "پرسیدن قبل از حذف", "Permanent delete (Shift+Delete) always asks.", "حذف همیشگی (Shift+Delete) همیشه می‌پرسد.", Toggle("confirm_delete")),
    (4, Copy, "Ask when names collide", "پرسیدن هنگام هم‌نامی", "Keep both, replace or skip. Off: always keep both.", "هر دو بمانند، جایگزین یا رد. خاموش: همیشه هر دو.", Toggle("ask_conflict")),
    (4, List, "Date column", "ستون تاریخ", "", "", Toggle("col_date")),
    (4, List, "Type column", "ستون نوع", "", "", Toggle("col_type")),
    (4, List, "Size column", "ستون حجم", "", "", Toggle("col_size")),
    (4, Code, "Git status", "وضعیت Git", "Needs git installed.", "نیاز به نصب git.", Toggle("git")),
    (5, Keyboard, "Shortcuts", "کلیدهای میان‌بر", "", "", Custom("shortcuts")),
    (6, Search, "Search subfolders while typing", "گشتن زیرپوشه‌ها هنگام تایپ", "All words must be in the name; ext:pdf or ext:tar.gz picks a type.", "همه‌ی کلمه‌ها باید در نام باشند؛ ext:pdf یا ext:tar.gz نوع را مشخص می‌کند.", Toggle("live_search")),
    (7, Desktop, "Dock", "Dock", "A replacement for the taskbar. More options are in its right-click menu.", "جایگزین Taskbar. گزینه‌های بیشتر با راست‌کلیک روی خود Dock.", Custom("dock")),
    (7, Music, "Island", "Island", "A small bar at the top of the screen for the clock, music, downloads and battery.", "نوار کوچک بالای صفحه برای ساعت، موسیقی، دانلود و باتری.", Custom("island")),
    (7, Download, "Downloader", "دانلودر", "Several connections, pause and resume.", "چنداتصالی، با توقف و ادامه.", Custom("downloads")),
    (7, Tasks, "Task Manager", "Task Manager", "Processes, performance and startup apps.", "پردازش‌ها، کارایی و برنامه‌های شروع.", Custom("tasks")),
    (8, Folder, "Folder menu in Windows", "منوی پوشه در ویندوز", "Keep FM.exe in one place. Press Remove completely before moving or deleting it.", "FM.exe را جابه‌جا نکنید؛ قبل از حذف «حذف کامل» را بزنید.", Custom("integration")),
    (8, Wrench, "Settings file", "فایل تنظیمات", "Everything on these pages is one text file.", "همه‌ی تنظیمات در یک فایل متنی است.", Custom("file")),
    (9, Info, "FM", "FM", "A light file manager written in Rust.", "مدیر فایل سبک، نوشته‌شده با Rust.", Custom("about")),
];

/// جست‌وجو با یک غلط تایپی
fn fuzzy(word: &str, text: &str) -> bool {
    if text.contains(word) {
        return true;
    }
    let w: Vec<char> = word.chars().collect();
    w.len() >= 4
        && text.split(|c: char| !c.is_alphanumeric()).any(|other| {
            let o: Vec<char> = other.chars().collect();
            if o.len() + 1 < w.len() {
                return false;
            }
            // مقایسه با ابتدای کلمه، با حداکثر یک تفاوت
            [w.len() - 1, w.len(), w.len() + 1].into_iter().filter(|&n| n <= o.len()).any(|n| distance(&w, &o[..n]) <= 1)
        })
}

/// فاصله‌ی ویرایشی؛ جابه‌جایی دو حرف کنار هم یک غلط است.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        d[i][0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// کلید روشن/خاموش
fn switch(ui: &mut Ui, pal: &Palette, value: &mut bool) {
    let (rect, r) = ui.allocate_exact_size(vec2(42.0, 22.0), Sense::click());
    if r.clicked() {
        *value = !*value;
    }
    let t = ui.ctx().animate_bool(r.id, *value);
    let p = ui.painter();
    if *value {
        p.rect_filled(rect, 11.0, pal.accent);
    } else {
        p.rect_stroke(rect, 11.0, Stroke::new(1.0, pal.dim), StrokeKind::Inside);
    }
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(pos2(x, rect.center().y), 6.5, if *value { pal.bg } else { pal.dim });
}

impl App {
    pub fn settings_page(&mut self, ui: &mut Ui, pal: &Palette, actions: &mut Vec<Action>) {
        let before = self.set.serialize();
        let size = self.set.font;
        let area = ui.available_rect_before_wrap();
        let side_width = if area.width() < 700.0 { 180.0 } else { 250.0 };
        let side = Rect::from_min_size(area.min + vec2(10.0, 8.0), vec2(side_width, area.height() - 8.0));
        let body = Rect::from_min_max(pos2(side.right() + 24.0, area.top()), area.max);
        ui.scope_builder(UiBuilder::new().id_salt("settings-side").max_rect(side), |ui| {
            ui.label(text::job(self.t("Settings", "تنظیمات"), size + 8.0, pal.text));
            ui.add_space(12.0);
            let hint = self.t("Search settings", "جست‌وجو در تنظیمات");
            ui.add(
                egui::TextEdit::singleline(&mut self.settings_search)
                    .hint_text(text::job(hint, size, pal.dim))
                    .margin(egui::Margin::symmetric(10, 8))
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            egui::ScrollArea::vertical().id_salt("settings-categories").show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (n, (icon, en, fa)) in CATEGORIES.iter().enumerate() {
                    let height = self.set.row + 8.0;
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
                    let on = self.settings_page == n && self.settings_search.is_empty();
                    if on || r.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(self.set.radius as u8), if on { pal.hover } else { pal.card });
                    }
                    if on {
                        ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(3.5, height - 20.0)), 2.0, pal.accent);
                    }
                    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(17.0, 17.0)), *icon, pal.text);
                    write(ui.painter(), pos2(rect.left() + 46.0, rect.center().y), self.t(en, fa), size, pal.text, rect.width() - 52.0);
                    if r.clicked() {
                        self.settings_page = n;
                        self.settings_search.clear();
                    }
                }
            });
        });
        ui.scope_builder(UiBuilder::new().id_salt("settings-body").max_rect(body), |ui| {
            ui.set_clip_rect(body);
            egui::ScrollArea::vertical().id_salt(("settings", self.settings_page)).auto_shrink(false).show(ui, |ui| {
                ui.set_max_width((body.width() - 24.0).min(900.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                self.settings_body(ui, pal, actions);
                ui.add_space(20.0);
            });
        });
        if before != self.set.serialize() {
            self.set.apply(&self.ctx);
            self.mark_dirty();
        }
    }

    fn settings_body(&mut self, ui: &mut Ui, pal: &Palette, actions: &mut Vec<Action>) {
        let size = self.set.font;
        let query = self.settings_search.trim().to_lowercase();
        let title = |ui: &mut Ui, s: &str| {
            ui.add_space(6.0);
            ui.label(text::job(s, size + 6.0, pal.text));
            ui.add_space(6.0);
        };
        if !query.is_empty() {
            title(ui, self.t("Search results", "نتایج جست‌وجو"));
            let mut found = 0;
            for item in ITEMS {
                let text = format!("{} {} {} {} {}", item.title.0, item.title.1, item.about.0, item.about.1, CATEGORIES[item.page].1).to_lowercase();
                if query.split_whitespace().all(|w| fuzzy(w, &text)) {
                    self.setting_card(ui, pal, item, actions);
                    found += 1;
                }
            }
            if found == 0 {
                ui.label(text::job(self.t("Nothing matches", "چیزی پیدا نشد"), size, pal.dim));
            }
            return;
        }
        let page = self.settings_page.min(CATEGORIES.len() - 1);
        title(ui, self.t(CATEGORIES[page].1, CATEGORIES[page].2));
        if page != 0 {
            for item in ITEMS.iter().filter(|i| i.page == page) {
                self.setting_card(ui, pal, item, actions);
            }
            return;
        }
        // نمای کلی: کارهای پرکاربرد و چیزهایی که تغییر داده‌اید
        ui.label(text::job(self.t("Common", "پرکاربرد"), size, pal.dim));
        for wanted in [Custom("mode"), Toggle("persian"), Toggle("hidden"), Custom("themes")] {
            if let Some(item) = ITEMS.iter().find(|i| i.control == wanted) {
                self.setting_card(ui, pal, item, actions);
            }
        }
        ui.add_space(10.0);
        ui.label(text::job(self.t("Changed from default", "تغییرداده‌شده"), size, pal.dim));
        let mut defaults = Settings::default();
        let mut any = false;
        for item in ITEMS {
            let changed = match item.control {
                Toggle(key) => self.set.flag_mut(key).map(|v| *v) != defaults.flag_mut(key).map(|v| *v),
                Slider(key, _) => self.set.num_mut(key).map(|v| *v.0) != defaults.num_mut(key).map(|v| *v.0),
                Custom(_) => false,
            };
            if changed {
                any = true;
                self.setting_card(ui, pal, item, actions);
            }
        }
        if !any {
            ui.label(text::job(self.t("Nothing yet", "هنوز چیزی تغییر نکرده"), size, pal.dim));
        }
    }

    fn setting_card(&mut self, ui: &mut Ui, pal: &Palette, item: &Item, actions: &mut Vec<Action>) {
        let size = self.set.font;
        let radius = CornerRadius::same((self.set.radius + 2.0) as u8);
        egui::Frame::new().fill(pal.card).stroke(Stroke::new(1.0, pal.line.gamma_multiply(0.7))).corner_radius(radius).inner_margin(16).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                icons::paint(ui.painter(), rect.shrink(6.0), item.icon, pal.text);
                ui.add_space(8.0);
                let control = match item.control {
                    Toggle(_) => 90.0,
                    Slider(..) => 260.0,
                    Custom(_) => 0.0,
                };
                let width = (ui.available_width() - control - 8.0).max(120.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(egui::Label::new(text::job(self.t(item.title.0, item.title.1), size + 1.0, pal.text)).wrap());
                    let about = self.t(item.about.0, item.about.1);
                    if !about.is_empty() {
                        ui.add(egui::Label::new(text::job(about, size - 2.0, pal.dim)).wrap());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match item.control {
                    Toggle(key) => {
                        let off = self.t("Off", "خاموش");
                        let on = self.t("On", "روشن");
                        if let Some(value) = self.set.flag_mut(key) {
                            switch(ui, pal, value);
                            ui.label(text::job(if *value { on } else { off }, size - 1.0, pal.text));
                        }
                    }
                    Slider(key, step) => {
                        if let Some((value, lo, hi)) = self.set.num_mut(key) {
                            ui.spacing_mut().slider_width = 180.0;
                            ui.add(egui::Slider::new(value, lo..=hi).step_by(step as f64));
                        }
                    }
                    Custom(_) => {}
                });
            });
            if let Custom(name) = item.control {
                ui.add_space(10.0);
                self.custom_setting(ui, pal, name, actions);
            }
        });
    }

    fn custom_setting(&mut self, ui: &mut Ui, pal: &Palette, name: &str, actions: &mut Vec<Action>) {
        let size = self.set.font;
        let fa = self.set.persian;
        let t = |en: &'static str, p: &'static str| if fa { p } else { en };
        match name {
            "mode" => {
                let tiles = [
                    (Icon::App, t("Beside Explorer", "کنار Explorer"), t("Just the app", "فقط خود برنامه"), Change::RestoreExplorer),
                    (Icon::Folder, t("Instead of Explorer", "به‌جای Explorer"), t("Folders open in FM", "پوشه‌ها با FM باز می‌شوند"), Change::MakeDefault),
                    (Icon::Desktop, t("Instead of Explorer, with the Dock", "به‌جای Explorer همراه Dock"), t("Also starts the Dock now", "Dock هم الان اجرا می‌شود"), Change::MakeDefault),
                ];
                ui.horizontal_wrapped(|ui| {
                    let width = if ui.available_width() > 420.0 { ((ui.available_width() - 12.0) / 2.0).floor() } else { ui.available_width() };
                    for (n, (icon, title, about, change)) in tiles.into_iter().enumerate() {
                        let (rect, r) = ui.allocate_exact_size(vec2(width, 72.0), Sense::click());
                        let on = self.set.mode as usize == n;
                        let radius = CornerRadius::same(self.set.radius as u8);
                        ui.painter().rect_filled(rect, radius, if on { pal.accent.gamma_multiply(0.18) } else if r.hovered() { pal.hover } else { pal.bg });
                        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, if on { pal.accent } else { pal.line }), StrokeKind::Inside);
                        icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 22.0, rect.top() + 24.0), vec2(16.0, 16.0)), icon, if on { pal.accent } else { pal.text });
                        write(ui.painter(), pos2(rect.left() + 40.0, rect.top() + 24.0), title, size, pal.text, width - 46.0);
                        write(ui.painter(), pos2(rect.left() + 14.0, rect.top() + 52.0), about, size - 2.0, pal.dim, width - 20.0);
                        if r.clicked() {
                            match crate::winshell::apply(change) {
                                Ok(()) => {
                                    self.set.mode = n as f32;
                                    if n == 2 {
                                        actions.push(Action::Tool("--dock"));
                                    }
                                }
                                Err(e) => self.status = e,
                            }
                        }
                    }
                });
                if !self.status.is_empty() {
                    ui.label(text::job(&self.status, size - 2.0, pal.dim));
                }
            }
            "themes" => self.page_themes(ui),
            "colors" => self.page_colors(ui),
            "presets" => {
                ui.horizontal_wrapped(|ui| {
                    for (name, row, font, radius, gap, icon) in [
                        (t("Compact", "فشرده"), 24.0, 13.0, 3.0, 3.0, 16.0),
                        (t("Default", "معمولی"), 30.0, 14.0, 8.0, 6.0, 18.0),
                        (t("Comfortable", "راحت"), 40.0, 15.0, 12.0, 8.0, 24.0),
                        (t("Square", "گوشه‌تیز"), 30.0, 14.0, 0.0, 4.0, 18.0),
                        (t("Touch", "لمسی"), 52.0, 17.0, 14.0, 10.0, 28.0),
                    ] {
                        if button(ui, name) {
                            (self.set.row, self.set.font, self.set.radius, self.set.gap, self.set.icon) = (row, font, radius, gap, icon);
                        }
                    }
                });
            }
            "font" => {
                let fonts = fonts();
                let current = fonts.iter().find(|f| f.1 == self.set.font_file).map_or(self.set.font_file.as_str(), |f| f.0).to_owned();
                egui::ComboBox::from_id_salt("font").selected_text(current).show_ui(ui, |ui| {
                    for (name, file) in &fonts {
                        ui.selectable_value(&mut self.set.font_file, file.to_string(), *name);
                    }
                });
            }
            "zoom" => {
                ui.horizontal(|ui| {
                    for z in [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75] {
                        ui.selectable_value(&mut self.set.zoom, z, format!("{:.0}%", z * 100.0));
                    }
                });
            }
            "wallpaper" => {
                let mut path = self.set.wallpaper.clone();
                if ui.add(egui::TextEdit::singleline(&mut path).desired_width(f32::INFINITY).hint_text("C:\\…\\photo.jpg")).changed() {
                    self.set.wallpaper = path.trim().trim_matches('"').to_owned();
                }
            }
            "shortcuts" => {
                egui::Grid::new("shortcuts").num_columns(2).spacing([30.0, 8.0]).striped(true).show(ui, |ui| {
                    for (keys, en, per) in [
                        ("Ctrl+T / Ctrl+W", "New / close tab", "تب تازه / بستن"), ("Ctrl+Shift+T", "Reopen closed tab", "باز کردن تب بسته‌شده"),
                        ("Ctrl+N", "New window", "پنجره‌ی تازه"), ("Alt+← → ↑", "Back, forward, up", "عقب، جلو، بالا"),
                        ("Ctrl+L", "Edit address", "ویرایش نشانی"), ("Ctrl+F", "Search box", "کادر جست‌وجو"),
                        ("Ctrl+C / X / V", "Copy, cut, paste (text becomes a file)", "کپی، برش، چسباندن (متن فایل می‌شود)"),
                        ("Ctrl+Z / Ctrl+Y", "Undo / redo", "برگرداندن / انجام دوباره"), ("Delete", "Recycle Bin", "سطل بازیافت"),
                        ("Shift+Delete", "Delete permanently", "حذف همیشگی"), ("F2", "Rename (many at once)", "تغییر نام (گروهی)"),
                        ("F3", "Dual pane", "دو پنل"), ("F6 / F7", "Copy / move to other pane", "کپی / انتقال به پنل دیگر"),
                        ("Space", "Preview", "پیش‌نمایش"), ("Ctrl+H", "Hidden files", "فایل‌های مخفی"), ("Ctrl+G", "Grid view", "نمای کاشی"),
                        ("Ctrl+Shift+P", "Command palette", "پالت فرمان"), ("Ctrl+,", "Settings", "تنظیمات"),
                        ("Middle click", "Open in new tab / close tab", "تب تازه / بستن تب"),
                        ("Ctrl + double click", "Open folder in other pane", "باز کردن پوشه در پنل دیگر"),
                    ] {
                        ui.label(text::job(keys, size - 1.0, pal.accent));
                        ui.label(text::job(t(en, per), size - 1.0, pal.text));
                        ui.end_row();
                    }
                });
            }
            "dock" => {
                let (mut on, island) = *self.addons.get_or_insert_with(|| {
                    (sys::is_running(crate::dock::TITLE) || sys::autostart("FMDock", "--dock", None), sys::autostart("FMIsland", "--island", None))
                });
                if ui.checkbox(&mut on, t("Dock on (starts with Windows; off removes it right away)", "Dock روشن (با ویندوز اجرا می‌شود؛ خاموش کردن همان لحظه برش می‌دارد)")).changed() {
                    crate::setup::dock(on);
                    self.addons = Some((on, island));
                }
                let mut dock = crate::dock::Config::load();
                let before = dock.clone();
                ui.checkbox(&mut dock.hide_taskbar, t("Use the Dock instead of the Windows taskbar", "Dock به‌جای Taskbar ویندوز"));
                let mut over = !dock.reserve;
                if ui.checkbox(&mut over, t("The Dock floats over windows (no empty strip below them)", "Dock روی برنامه‌ها بیفتد (زیرشان جای خالی نماند)")).changed() {
                    dock.reserve = !over;
                }
                ui.checkbox(&mut dock.autohide, t("Auto-hide", "پنهان شدن خودکار"));
                ui.checkbox(&mut dock.tray_icons, t("Show the ^ button with other apps' tray icons", "دکمه‌ی فلش برای آیکون‌های کنار ساعتِ برنامه‌ها"));
                ui.add(egui::Slider::new(&mut dock.margin, 0.0..=40.0).step_by(1.0).text(t("Distance from the edge", "فاصله از لبه")));
                ui.add(egui::Slider::new(&mut dock.icon, 24.0..=72.0).step_by(1.0).text(t("Icon size", "اندازه‌ی آیکون")));
                if dock != before {
                    dock.save();
                }
            }
            "island" => {
                let (dock, mut on) = *self.addons.get_or_insert_with(|| {
                    (sys::is_running(crate::dock::TITLE) || sys::autostart("FMDock", "--dock", None), sys::autostart("FMIsland", "--island", None))
                });
                if ui.checkbox(&mut on, t("Island on", "Island روشن")).changed() {
                    crate::setup::island(on);
                    self.addons = Some((dock, on));
                }
                ui.add(egui::Slider::new(&mut self.set.island_ms, 100.0..=1200.0).step_by(10.0).suffix(" ms").text(t("Opening and closing time (higher is slower)", "مدت باز و بسته شدن (بیشتر یعنی آرام‌تر)")));
            }
            "downloads" => {
                if button(ui, t("Open the downloader", "باز کردن دانلودر")) {
                    actions.push(Action::Tool("--downloads"));
                }
            }
            "tasks" => {
                if button(ui, t("Open Task Manager", "باز کردن Task Manager")) {
                    actions.push(Action::Tool("--tasks"));
                }
            }
            "integration" => {
                ui.horizontal_wrapped(|ui| {
                    for (name, change) in [(t("Add to folder menu", "افزودن به منوی پوشه"), Change::AddMenu), (t("Remove completely", "حذف کامل"), Change::RemoveMenu)] {
                        if button(ui, name) {
                            actions.push(Action::Windows(change));
                        }
                    }
                });
            }
            "file" => {
                if let Some(path) = shared::config_file("settings.txt") {
                    ui.label(text::job(&path.display().to_string(), size - 2.0, pal.dim));
                    if button(ui, t("Show folder", "نمایش پوشه")) {
                        actions.push(Action::Go(path.parent().map(std::path::Path::to_owned)));
                    }
                }
            }
            "about" => {
                ui.label(text::job(&format!("FM {}", env!("CARGO_PKG_VERSION")), size, pal.text));
            }
            _ => {}
        }
    }

    fn page_themes(&mut self, ui: &mut Ui) {
        let all: Vec<Palette> = PALETTES.iter().chain(&self.set.custom).cloned().collect();
        ui.horizontal_wrapped(|ui| {
            for (n, p) in all.iter().enumerate() {
                if swatch(ui, p, n == self.set.theme) {
                    self.set.theme = n;
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if button(ui, self.t("Duplicate & edit", "کپی و ویرایش")) {
                if self.set.theme >= PALETTES.len() {
                    let mut copy = self.set.palette();
                    copy.name = format!("{} +", copy.name).into();
                    self.set.custom.push(copy);
                    self.set.theme = PALETTES.len() + self.set.custom.len() - 1;
                } else {
                    self.set.editable();
                }
                }
            if button(ui, self.t("Export (copy code)", "خروجی (کپی کد)")) {
                self.ctx.copy_text(self.set.palette().encode());
            }
            if self.set.theme >= PALETTES.len() && button(ui, self.t("Delete theme", "حذف تم")) {
                self.set.custom.remove(self.set.theme - PALETTES.len());
                self.set.theme = 0;
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.import).desired_width(360.0).hint_text("name;true;101010;…"));
            if button(ui, self.t("Import", "ورود تم")) {
                match Palette::decode(&self.import) {
                    Some(p) => {
                        self.set.custom.push(p);
                        self.set.theme = PALETTES.len() + self.set.custom.len() - 1;
                        self.import.clear();
                    }
                    None => self.status = self.t("Invalid theme code", "کد تم نامعتبر است").into(),
                }
            }
        });
    }

    fn page_colors(&mut self, ui: &mut Ui) {
        label(ui, self.t("Changing a built-in theme creates your own copy.", "تغییر تم آماده یک نسخه‌ی شخصی می‌سازد."));
        let current = self.set.palette();
        let mut edited = current.clone();
        let persian = self.set.persian;
        egui::Grid::new("colors").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
            for ((en, fa), color) in COLOR_NAMES.iter().zip(edited.colors_mut()) {
                label(ui, if persian { fa } else { en });
                ui.color_edit_button_srgba(color);
                ui.end_row();
            }
        });
        let mut dark = edited.dark;
        ui.checkbox(&mut dark, text::job(self.t("Dark base", "پایه‌ی تیره"), 13.5, Color32::PLACEHOLDER));
        edited.dark = dark;
        if edited.encode() != current.encode() {
            let slot = self.set.editable();
            let name = slot.name.clone();
            *slot = edited;
            slot.name = name;
        }
        if self.set.theme >= PALETTES.len() {
            let i = self.set.theme - PALETTES.len();
            ui.horizontal(|ui| {
                label(ui, self.t("Theme name", "نام تم"));
                let mut name = self.set.custom[i].name.to_string();
                if ui.text_edit_singleline(&mut name).changed() {
                    self.set.custom[i].name = name.replace([';', '\n'], " ").into();
                }
            });
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_typo_is_forgiven() {
        assert!(fuzzy("hidden", "hidden files"));
        assert!(fuzzy("hiden", "hidden files"));
        assert!(fuzzy("lagnuage", "language"));
        assert!(!fuzzy("zebra", "hidden files"));
    }

    #[test]
    fn every_setting_key_exists() {
        let mut set = Settings::default();
        for item in ITEMS {
            match item.control {
                Toggle(key) => assert!(set.flag_mut(key).is_some(), "{key}"),
                Slider(key, _) => assert!(set.num_mut(key).is_some(), "{key}"),
                Custom(_) => {}
            }
        }
    }
}
