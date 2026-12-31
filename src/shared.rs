//! چیزهایی که Dock و Task Manager و Downloader از مدیر فایل به ارث می‌برند: تم، فونت و اجرای بخش‌ها.
use crate::{
    text,
    theme::{Palette, Settings},
};
use eframe::egui::{self, Color32, Ui};
use std::time::{Duration, Instant, SystemTime};

/// تم مدیر فایل را دنبال می‌کند؛ هر تغییر آن‌جا حدود یک ثانیه بعد این‌جا دیده می‌شود.
pub struct Theme {
    pub set: Settings,
    pub pal: Palette,
    stamp: Option<SystemTime>,
    checked: Instant,
    font: String,
}

fn settings_stamp() -> Option<SystemTime> {
    std::fs::metadata(config_file("settings.txt")?).ok()?.modified().ok()
}

impl Theme {
    pub fn new(ctx: &egui::Context) -> Self {
        let set = Settings::load();
        crate::load_fonts(ctx, &set.font_file);
        set.apply(ctx);
        let (pal, font) = (set.palette(), set.font_file.clone());
        Theme { set, pal, stamp: settings_stamp(), checked: Instant::now(), font }
    }

    pub fn follow(&mut self, ctx: &egui::Context) {
        if self.checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.checked = Instant::now();
        let stamp = settings_stamp();
        if stamp != self.stamp {
            self.stamp = stamp;
            self.set = Settings::load();
            self.pal = self.set.palette();
            if self.font != self.set.font_file {
                self.font = self.set.font_file.clone();
                crate::load_fonts(ctx, &self.font);
            }
            self.set.apply(ctx);
        }
    }

    /// متن مطابق زبان انتخاب‌شده
    pub fn t<'a>(&self, en: &'a str, fa: &'a str) -> &'a str {
        if self.set.persian { fa } else { en }
    }

    /// متنی که فارسی را درست می‌چیند
    pub fn label(&self, ui: &mut Ui, s: &str, color: Color32) -> egui::Response {
        ui.add(egui::Label::new(text::job(s, self.set.font, color)).truncate())
    }
}

pub fn config_file(name: &str) -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("FM").join(name))
}

/// اول کامل در فایل موقت می‌نویسد تا قطع برق فایل را نیمه‌کاره نگذارد.
pub fn save_text(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// یک بخش دیگر FM را در پنجره‌ی خودش اجرا می‌کند.
pub fn launch(args: &[&str]) -> std::io::Result<()> {
    std::process::Command::new(std::env::current_exe()?).args(args).spawn().map(drop)
}

pub fn run(title: &str, size: [f32; 2], app: impl FnOnce(&egui::Context) -> Box<dyn eframe::App> + 'static) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_inner_size(size).with_min_inner_size([520.0, 360.0]).with_icon(crate::app_icon()),
        ..Default::default()
    };
    eframe::run_native(title, options, Box::new(|cc| Ok(app(&cc.egui_ctx))))
}
