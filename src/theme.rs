//! تم‌ها، تنظیمات ظاهر، ذخیره‌ی تنظیمات و تاریخ شمسی.
use chrono::{DateTime, Datelike, Local, Timelike};
use eframe::egui::{self, Color32, CornerRadius, Stroke};
use std::{borrow::Cow, path::PathBuf, time::SystemTime};

#[derive(Clone)]
pub struct Palette {
    pub name: Cow<'static, str>,
    pub dark: bool,
    pub bg: Color32,
    pub side: Color32,
    pub card: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub line: Color32,
    pub accent: Color32,
    pub folder: Color32,
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

macro_rules! palette {
    ($n:expr, $d:expr, $bg:expr, $side:expr, $card:expr, $hover:expr, $text:expr, $dim:expr, $line:expr, $acc:expr, $folder:expr) => {
        Palette { name: Cow::Borrowed($n), dark: $d, bg: c($bg), side: c($side), card: c($card), hover: c($hover), text: c($text), dim: c($dim), line: c($line), accent: c($acc), folder: c($folder) }
    };
}

pub const PALETTES: [Palette; 24] = [
    palette!("Rusty", true, 0x202020, 0x292929, 0x2d2d2d, 0x3a3a3a, 0xf2f2f2, 0x9d9d9d, 0x3b3b3b, 0x76b9ed, 0xf5c451),
    palette!("Midnight", true, 0x0f1422, 0x141b2d, 0x1a2338, 0x243050, 0xe6ebf5, 0x8591ab, 0x243050, 0x7c8cff, 0x8b9cff),
    palette!("OLED", true, 0x000000, 0x0a0a0a, 0x121212, 0x1f1f1f, 0xf2f2f2, 0x8a8a8a, 0x222222, 0x22d3ee, 0x22d3ee),
    palette!("Nord", true, 0x2e3440, 0x333a47, 0x3b4252, 0x434c5e, 0xeceff4, 0xa3adc0, 0x434c5e, 0x88c0d0, 0x81a1c1),
    palette!("Dracula", true, 0x282a36, 0x21222c, 0x313341, 0x44475a, 0xf8f8f2, 0x9aa0c3, 0x44475a, 0xbd93f9, 0xffb86c),
    palette!("Forest", true, 0x151c18, 0x1a231e, 0x212c26, 0x2c3a32, 0xe4efe8, 0x8ca394, 0x2c3a32, 0x4ade80, 0x86c06c),
    palette!("Sunset", true, 0x211a1d, 0x281f23, 0x32272c, 0x42333a, 0xf7ebee, 0xb0969f, 0x42333a, 0xfb7185, 0xfdba74),
    palette!("Tokyo Night", true, 0x1a1b26, 0x16161e, 0x24283b, 0x2f334d, 0xc0caf5, 0x737aa2, 0x2f334d, 0x7aa2f7, 0x7aa2f7),
    palette!("Catppuccin", true, 0x1e1e2e, 0x181825, 0x313244, 0x45475a, 0xcdd6f4, 0x9399b2, 0x313244, 0xcba6f7, 0x89b4fa),
    palette!("Gruvbox", true, 0x282828, 0x1d2021, 0x3c3836, 0x504945, 0xebdbb2, 0xa89984, 0x504945, 0xfe8019, 0xfabd2f),
    palette!("One Dark", true, 0x282c34, 0x21252b, 0x2c313a, 0x3a404b, 0xd7dae0, 0x7f848e, 0x3a404b, 0x61afef, 0xe5c07b),
    palette!("Monokai", true, 0x272822, 0x1e1f1c, 0x34352f, 0x45473e, 0xf8f8f2, 0xa59f85, 0x45473e, 0xa6e22e, 0xe6db74),
    palette!("Rose Pine", true, 0x191724, 0x1f1d2e, 0x26233a, 0x393552, 0xe0def4, 0x908caa, 0x393552, 0xebbcba, 0xf6c177),
    palette!("Cyberpunk", true, 0x0d0221, 0x150734, 0x1f0f47, 0x33196b, 0xf5f0ff, 0x9d8ac7, 0x33196b, 0xff2a9d, 0x05d9e8),
    palette!("Matrix", true, 0x050a05, 0x0a120a, 0x0f1c0f, 0x173017, 0xc8ffc8, 0x5fa35f, 0x173017, 0x39ff14, 0x2ecc40),
    palette!("Ocean", true, 0x0b1c24, 0x0f252f, 0x14313e, 0x1d4455, 0xe0f4f8, 0x7fa8b5, 0x1d4455, 0x2dd4bf, 0x38bdf8),
    palette!("Light", false, 0xfbfbfd, 0xf1f2f6, 0xffffff, 0xe6e9f0, 0x1b1d23, 0x6b7080, 0xdfe2ea, 0x2563eb, 0xf0b429),
    palette!("Solarized", false, 0xfdf6e3, 0xeee8d5, 0xfffbf0, 0xe4ddc6, 0x3c4f55, 0x7b8b8d, 0xddd6c1, 0x268bd2, 0xb58900),
    palette!("Paper", false, 0xf7f3ee, 0xede7df, 0xfffcf8, 0xe2dacf, 0x2b2620, 0x7d7468, 0xddd4c8, 0xc2410c, 0xd19a4a),
    palette!("GitHub", false, 0xffffff, 0xf6f8fa, 0xffffff, 0xeaeef2, 0x1f2328, 0x656d76, 0xd0d7de, 0x0969da, 0x54aeff),
    palette!("Latte", false, 0xeff1f5, 0xe6e9ef, 0xffffff, 0xccd0da, 0x4c4f69, 0x7c7f93, 0xccd0da, 0x8839ef, 0x1e66f5),
    palette!("Mint", false, 0xf4fbf8, 0xe6f4ee, 0xffffff, 0xd5ebe1, 0x14332a, 0x5b7a6f, 0xd5ebe1, 0x0d9488, 0x14b8a6),
    palette!("Sakura", false, 0xfff7f9, 0xfdebf0, 0xffffff, 0xf9d9e3, 0x3f2630, 0x8c6674, 0xf3d3dd, 0xdb2777, 0xf472b6),
    palette!("High Contrast", true, 0x000000, 0x000000, 0x000000, 0x333333, 0xffffff, 0xdddddd, 0xffffff, 0xffff00, 0xffff00),
];

pub const COLOR_NAMES: [(&str, &str); 9] = [
    ("Background", "پس‌زمینه"), ("Sidebar & bars", "نوارها"), ("Cards", "کارت‌ها"), ("Hover", "زیر ماوس"),
    ("Text", "متن"), ("Secondary text", "متن کم‌رنگ"), ("Borders", "خط‌ها"), ("Accent", "رنگ اصلی"), ("Folders", "پوشه‌ها"),
];

impl Palette {
    pub fn colors_mut(&mut self) -> [&mut Color32; 9] {
        [&mut self.bg, &mut self.side, &mut self.card, &mut self.hover, &mut self.text, &mut self.dim, &mut self.line, &mut self.accent, &mut self.folder]
    }

    /// قالب اشتراک‌گذاری: `نام;dark;رنگ‌ها...`
    pub fn encode(&self) -> String {
        let mut copy = self.clone();
        let colors: Vec<String> = copy.colors_mut().iter().map(|c| format!("{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())).collect();
        format!("{};{};{}", self.name.replace([';', '\n', '\r'], " "), self.dark, colors.join(";"))
    }

    pub fn decode(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.trim().split(';').collect();
        if parts.len() != 11 {
            return None;
        }
        let mut p = PALETTES[0].clone();
        p.name = Cow::Owned(parts[0].to_owned());
        p.dark = parts[1] == "true";
        for (slot, hex) in p.colors_mut().into_iter().zip(&parts[2..]) {
            *slot = c(u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?);
        }
        Some(p)
    }
}

macro_rules! settings {
    (flags: $($f:ident = $fd:expr),*; numbers: $($n:ident = $nd:expr, $lo:expr, $hi:expr);*) => {
        #[derive(Clone)]
        pub struct Settings {
            pub theme: usize,
            pub custom: Vec<Palette>,
            pub font_file: String,
            pub wallpaper: String,
            $(pub $f: bool,)*
            $(pub $n: f32,)*
            pub pinned: Vec<PathBuf>,
            pub tabs: Vec<PathBuf>,
            pub tags: Vec<(usize, PathBuf)>,
            /// رنگ و نام تگ‌ها؛ کاربر می‌تواند اضافه و حذف کند
            pub tag_defs: Vec<(Color32, String)>,
            /// نام دلخواه پوشه‌های سنجاق‌شده
            pub pin_names: Vec<(PathBuf, String)>,
        }

        impl Default for Settings {
            fn default() -> Self {
                Settings {
                    theme: 0, custom: vec![], font_file: "segoeui.ttf".into(), wallpaper: String::new(),
                    $($f: $fd,)* $($n: $nd,)* pinned: vec![], tabs: vec![], tags: vec![], pin_names: vec![],
                    tag_defs: TAGS.iter().map(|t| (t.0, t.1.to_string())).collect(),
                }
            }
        }

        impl Settings {
            pub fn flag_mut(&mut self, key: &str) -> Option<&mut bool> {
                match key {
                    $(stringify!($f) => Some(&mut self.$f),)*
                    _ => None,
                }
            }

            /// (مقدار، کمینه، بیشینه)
            pub fn num_mut(&mut self, key: &str) -> Option<(&mut f32, f32, f32)> {
                match key {
                    $(stringify!($n) => Some((&mut self.$n, $lo, $hi)),)*
                    _ => None,
                }
            }

            fn set_field(&mut self, key: &str, v: &str) {
                match key {
                    $(stringify!($f) => self.$f = v == "true",)*
                    $(stringify!($n) => self.$n = v.parse::<f32>().ok().filter(|x| x.is_finite()).map_or($nd, |x| x.clamp($lo, $hi)),)*
                    _ => {}
                }
            }

            fn fields(&self) -> String {
                let mut out = String::new();
                $(out += &format!("{}={}\n", stringify!($f), self.$f);)*
                $(out += &format!("{}={}\n", stringify!($n), self.$n);)*
                out
            }
        }
    };
}

settings!(
    flags: persian = false, jalali = false, hidden = false, extensions = true, stripes = false, sidebar = true,
        sidebar_right = false, toolbar = true, statusbar = true, preview = false, restore = true,
        col_date = true, col_type = true, col_size = true, outline_icons = false, system_icons = true, borders = false, animations = true,
        git = false, titlebar = true, live_search = true, ask_conflict = true, confirm_delete = true,
        commandbar = true, filter_panel = false;
    numbers: font = 14.0, 11.0, 22.0; row = 28.0, 22.0, 56.0; radius = 8.0, 0.0, 18.0; tile = 108.0, 80.0, 220.0;
        zoom = 1.0, 0.7, 2.0; icon = 18.0, 14.0, 30.0; stroke = 1.0, 0.6, 2.0; wall_opacity = 0.25, 0.05, 1.0;
        panel_opacity = 0.85, 0.3, 1.0; island_ms = 350.0, 100.0, 1200.0; gap = 6.0, 2.0, 14.0;
        view = 0.0, 0.0, 4.0; group = 0.0, 0.0, 3.0; folded = 0.0, 0.0, 255.0; mode = 0.0, 0.0, 2.0
);

impl Settings {
    fn file() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("FM").join("settings.txt"))
    }

    pub fn load() -> Self {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        let mut theme = 0;
        for (key, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "theme" => theme = v.parse().unwrap_or(0),
                "custom" => s.custom.extend(Palette::decode(v)),
                "font_file" => s.font_file = v.into(),
                "wallpaper" => s.wallpaper = v.into(),
                "pin" => s.pinned.push(v.into()),
                "tab" => s.tabs.push(v.into()),
                // نسخه‌های قبلی: grid=true یعنی نمای کاشی
                "grid" => {
                    if v == "true" {
                        s.view = 1.0;
                    }
                }
                "tagdefs" => s.tag_defs.clear(),
                "tagdef" => {
                    if let Some((hex, name)) = v.split_once('|') {
                        if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                            s.tag_defs.push((c(rgb), name.into()));
                        }
                    }
                }
                "pinname" => {
                    if let Some((name, path)) = v.split_once('|') {
                        s.pin_names.push((path.into(), name.into()));
                    }
                }
                "tag" => {
                    if let Some((n, p)) = v.split_once('|') {
                        if let Ok(n) = n.parse::<usize>() {
                            s.tags.push((n, p.into()));
                        }
                    }
                }
                _ => s.set_field(key, v),
            }
        }
        let defs = s.tag_defs.len();
        s.tags.retain(|t| t.0 < defs);
        s.theme = theme.min(PALETTES.len() + s.custom.len() - 1);
        s
    }

    pub fn serialize(&self) -> String {
        let mut out = format!("theme={}\nfont_file={}\nwallpaper={}\n", self.theme, self.font_file, self.wallpaper);
        out += &self.fields();
        for p in &self.custom {
            out += &format!("custom={}\n", p.encode());
        }
        for p in &self.pinned {
            out += &format!("pin={}\n", p.display());
        }
        out += "tagdefs=1\n";
        for (color, name) in &self.tag_defs {
            out += &format!("tagdef={:02x}{:02x}{:02x}|{name}\n", color.r(), color.g(), color.b());
        }
        for (path, name) in &self.pin_names {
            out += &format!("pinname={name}|{}\n", path.display());
        }
        for p in &self.tabs {
            out += &format!("tab={}\n", p.display());
        }
        for (n, p) in &self.tags {
            out += &format!("tag={n}|{}\n", p.display());
        }
        out
    }

    pub fn save(&self) {
        if let Some(f) = Self::file() {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(f, self.serialize());
        }
    }

    pub fn palette(&self) -> Palette {
        match self.theme.checked_sub(PALETTES.len()) {
            Some(i) => self.custom.get(i).unwrap_or(&PALETTES[0]).clone(),
            None => PALETTES[self.theme].clone(),
        }
    }

    /// تم فعلی را قابل ویرایش می‌کند (تم‌های آماده اول کپی می‌شوند).
    pub fn editable(&mut self) -> &mut Palette {
        if self.theme < PALETTES.len() {
            let mut copy = PALETTES[self.theme].clone();
            copy.name = Cow::Owned(format!("{} {}", copy.name, self.custom.len() + 1));
            self.custom.push(copy);
            self.theme = PALETTES.len() + self.custom.len() - 1;
        }
        &mut self.custom[self.theme - PALETTES.len()]
    }

    pub fn tag_of(&self, path: &std::path::Path) -> Option<usize> {
        self.tags.iter().find(|(_, p)| p == path).map(|(n, _)| *n)
    }

    /// نام نمایشی تگ؛ نام‌های پیش‌فرض ترجمه می‌شوند
    pub fn tag_name(&self, n: usize) -> String {
        let Some((_, name)) = self.tag_defs.get(n) else { return String::new() };
        match TAGS.iter().find(|t| t.1 == name) {
            Some(t) if self.persian => t.2.into(),
            _ => name.clone(),
        }
    }

    pub fn tag_color(&self, n: usize) -> Color32 {
        self.tag_defs.get(n).map_or(Color32::GRAY, |t| t.0)
    }

    pub fn remove_tag(&mut self, n: usize) {
        if n >= self.tag_defs.len() {
            return;
        }
        self.tag_defs.remove(n);
        self.tags.retain(|t| t.0 != n);
        for t in &mut self.tags {
            if t.0 > n {
                t.0 -= 1;
            }
        }
    }

    /// بعد از انتقال یا تغییر نام، تگ و سنجاق دنبال فایل می‌روند.
    pub fn moved(&mut self, old: &std::path::Path, new: &std::path::Path) {
        for p in self.tags.iter_mut().map(|t| &mut t.1).chain(self.pinned.iter_mut()).chain(self.pin_names.iter_mut().map(|t| &mut t.0)) {
            if let Ok(rest) = p.strip_prefix(old) {
                *p = if rest.as_os_str().is_empty() { new.to_owned() } else { new.join(rest) };
            }
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        let p = self.palette();
        let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.card;
        v.extreme_bg_color = p.card;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, p.accent);
        v.hyperlink_color = p.accent;
        v.override_text_color = Some(p.text);
        v.slider_trailing_fill = true;
        let radius = CornerRadius::same(self.radius as u8);
        v.window_corner_radius = radius;
        v.menu_corner_radius = radius;
        for (w, fill) in [
            (&mut v.widgets.noninteractive, p.card),
            (&mut v.widgets.inactive, p.card),
            (&mut v.widgets.hovered, p.hover),
            (&mut v.widgets.active, p.hover),
            (&mut v.widgets.open, p.hover),
        ] {
            w.corner_radius = radius;
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, p.line);
            w.fg_stroke.color = p.text;
        }
        // دستگیره‌ی اسلایدر و کادر تیک باید روی پنجره دیده شوند
        v.widgets.inactive.bg_fill = p.hover;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.dim.gamma_multiply(0.5));
        ctx.set_theme(if p.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.set_visuals(v);
        let (size, gap, animate) = (self.font, self.gap, self.animations);
        ctx.all_styles_mut(|s| {
            for (style, font) in s.text_styles.iter_mut() {
                font.size = match style {
                    egui::TextStyle::Heading => size + 6.0,
                    egui::TextStyle::Small => size - 3.0,
                    _ => size,
                };
            }
            s.spacing.button_padding = egui::vec2(10.0, 5.0);
            s.spacing.item_spacing = egui::vec2(gap + 2.0, gap);
            s.animation_time = if animate { 0.12 } else { 0.0 };
        });
        ctx.set_zoom_factor(self.zoom);
    }
}

pub const TAGS: [(Color32, &str, &str); 6] = [
    (c(0xef4444), "Red", "قرمز"), (c(0xf97316), "Orange", "نارنجی"), (c(0xeab308), "Yellow", "زرد"),
    (c(0x22c55e), "Green", "سبز"), (c(0x3b82f6), "Blue", "آبی"), (c(0xa855f7), "Purple", "بنفش"),
];

pub fn jalali(gy: i32, gm: u32, gd: u32) -> (i32, u32, u32) {
    const BEFORE: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let gy2 = if gm > 2 { gy + 1 } else { gy };
    let mut days = 355_666 + 365 * gy + (gy2 + 3) / 4 - (gy2 + 99) / 100 + (gy2 + 399) / 400 + gd as i32 + BEFORE[gm as usize - 1];
    let mut jy = -1595 + 33 * (days / 12053);
    days %= 12053;
    jy += 4 * (days / 1461);
    days %= 1461;
    if days > 365 {
        jy += (days - 1) / 365;
        days = (days - 1) % 365;
    }
    let (jm, jd) = if days < 186 { (1 + days / 31, 1 + days % 31) } else { (7 + (days - 186) / 30, 1 + (days - 186) % 30) };
    (jy, jm as u32, jd as u32)
}

pub fn date(time: Option<SystemTime>, persian_calendar: bool) -> String {
    let Some(time) = time else { return String::new() };
    let t: DateTime<Local> = time.into();
    let (y, m, d) = if persian_calendar { jalali(t.year(), t.month(), t.day()) } else { (t.year(), t.month(), t.day()) };
    format!("{y}/{m:02}/{d:02}  {:02}:{:02}", t.hour(), t.minute())
}

pub fn human_size(bytes: u64) -> String {
    let mut v = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1024.0 {
            return if unit == "B" { format!("{bytes} B") } else { format!("{v:.1} {unit}") };
        }
        v /= 1024.0;
    }
    format!("{v:.1} TB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jalali_dates() {
        assert_eq!(jalali(2026, 3, 21), (1405, 1, 1));
        assert_eq!(jalali(2026, 12, 29), (1405, 10, 8));
        assert_eq!(jalali(2025, 3, 20), (1403, 12, 30));
    }

    #[test]
    fn settings_roundtrip() {
        let mut s = Settings { theme: 4, jalali: true, row: 40.0, ..Default::default() };
        s.pinned.push("C:\\x=y".into());
        s.tags.push((2, "a|b".into()));
        s.editable().accent = c(0x010203);
        let t = Settings::parse(&s.serialize());
        assert_eq!((t.theme, t.jalali, t.row), (PALETTES.len(), true, 40.0));
        assert_eq!((t.palette().accent, t.pinned, t.tags), (c(0x010203), s.pinned, s.tags));
        assert!(Palette::decode("x;true;zz").is_none());
        // حذف تگ شماره‌ی بقیه را جابه‌جا می‌کند
        let mut s = Settings::default();
        s.tags = vec![(0, "a".into()), (2, "b".into())];
        s.remove_tag(0);
        let t = Settings::parse(&s.serialize());
        assert_eq!((t.tags, t.tag_defs.len()), (vec![(1, PathBuf::from("b"))], 5));
        assert_eq!(Settings::parse("grid=true").view, 1.0);
    }
}
