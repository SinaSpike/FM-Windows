//! منوی جست‌وجو: برنامه‌ها، تنظیمات ویندوز و فایل‌ها. فقط وقتی باز است حافظه می‌گیرد.
use crate::{
    dock,
    icons::{self, Icon},
    shared::{self, Theme},
    sys, text, win,
};
use eframe::egui::{self, Color32, Key, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

pub const TITLE: &str = "FM Search";

#[derive(Clone)]
struct Entry {
    name: String,
    lower: String,
    target: String,
    detail: &'static str,
    icon: Icon,
}

fn entry(name: String, target: String, detail: &'static str, icon: Icon) -> Entry {
    Entry { lower: name.to_lowercase(), name, target, detail, icon }
}

const PAGES: [(&str, &str); 12] = [
    ("Settings", "ms-settings:"),
    ("Display settings", "ms-settings:display"),
    ("Sound settings", "ms-settings:sound"),
    ("Wi-Fi settings", "ms-settings:network-wifi"),
    ("Bluetooth & devices", "ms-settings:bluetooth"),
    ("Installed apps", "ms-settings:appsfeatures"),
    ("Default apps", "ms-settings:defaultapps"),
    ("Windows Update", "ms-settings:windowsupdate"),
    ("Power & sleep", "ms-settings:powersleep"),
    ("Personalization", "ms-settings:personalization"),
    ("Control Panel", "control.exe"),
    ("Recycle Bin", "shell:RecycleBinFolder"),
];

/// فایل‌های پوشه‌های خود کاربر، با سقف تعداد و عمق
fn index_files() -> Vec<Entry> {
    let roots = [dirs::desktop_dir(), dirs::document_dir(), dirs::download_dir(), dirs::picture_dir(), dirs::video_dir(), dirs::audio_dir()];
    let mut queue: std::collections::VecDeque<(PathBuf, u8)> = roots.into_iter().flatten().map(|p| (p, 0)).collect();
    let mut out = vec![];
    while let Some((dir, depth)) = queue.pop_front() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if out.len() >= 30_000 {
                return out;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "node_modules" || name == "target" || name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let folder = e.file_type().is_ok_and(|t| t.is_dir());
            if folder && depth < 4 {
                queue.push_back((e.path(), depth + 1));
            }
            out.push(entry(name, e.path().to_string_lossy().into_owned(), if folder { "Folder" } else { "File" }, if folder { Icon::Folder } else { Icon::File }));
        }
    }
    out
}

/// نام‌هایی که با جست‌وجو شروع می‌شوند جلوتر می‌آیند.
fn rank(list: &[Entry], needle: &str, limit: usize) -> Vec<Entry> {
    let words: Vec<&str> = needle.split_whitespace().collect();
    let mut found: Vec<&Entry> = list.iter().filter(|e| words.iter().all(|w| e.lower.contains(w))).collect();
    found.sort_by_key(|e| (!e.lower.starts_with(needle), e.lower.len()));
    found.into_iter().take(limit).cloned().collect()
}

struct App {
    theme: Theme,
    query: String,
    apps: Vec<Entry>,
    pinned: Vec<Entry>,
    files: Vec<Entry>,
    incoming: Receiver<Vec<Entry>>,
    installed: Receiver<Vec<(String, String)>>,
    selected: usize,
    had_focus: bool,
    opened: Instant,
    confirm: Option<usize>,
    icons: HashMap<String, Option<TextureHandle>>,
}

pub fn run() -> eframe::Result {
    // زدن دوباره‌ی دکمه، منو را می‌بندد
    if !win::single_instance("FM-Search-single") {
        sys::close_window(TITLE);
        return Ok(());
    }
    let size = vec2(620.0, 560.0);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(TITLE).with_inner_size(size).with_decorations(false).with_always_on_top().with_resizable(false).with_taskbar(false).with_icon(crate::app_icon()),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| {
        let (tx, incoming) = channel();
        let ctx = cc.egui_ctx.clone();
        let (found, installed) = channel();
        let repaint = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let _ = found.send(crate::apps::installed());
            repaint.request_repaint();
        });
        std::thread::spawn(move || {
            let _ = tx.send(index_files());
            ctx.request_repaint();
        });
        let mut apps: Vec<Entry> = dock::start_menu().into_iter().map(|(name, path)| entry(name, path.to_string_lossy().into_owned(), "App", Icon::App)).collect();
        apps.extend(PAGES.iter().map(|(name, target)| entry((*name).into(), (*target).into(), "Windows", Icon::Settings)));
        let pinned = dock::Config::load()
            .items
            .iter()
            .filter(|i| !i.starts_with("fm:") && *i != "|")
            .map(|i| entry(dock::stem(i), i.clone(), "App", Icon::App))
            .collect();
        Ok(Box::new(App { theme: Theme::new(&cc.egui_ctx), query: String::new(), apps, pinned, files: vec![], incoming, installed, selected: 0, had_focus: false, opened: Instant::now(), confirm: None, icons: HashMap::new() }))
    }))
}

impl App {
    fn icon(&mut self, ui: &Ui, rect: Rect, e: &Entry) {
        if !e.target.ends_with(':') && !e.target.starts_with("ms-") {
            let ctx = ui.ctx();
            let texture = self.icons.entry(e.target.clone()).or_insert_with(|| {
                win::icon(std::path::Path::new(&e.target)).map(|i| ctx.load_texture(&e.target, i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR }))
            });
            if let Some(t) = texture {
                ui.painter().image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                return;
            }
        }
        icons::paint(ui.painter(), rect, e.icon, self.theme.pal.accent);
    }

    fn launch(&self, ui: &Ui, e: &Entry) {
        if let Err(error) = sys::open(&e.target) {
            eprintln!("{}: {error}", e.target);
        }
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn results(&self) -> Vec<Entry> {
        let needle = self.query.trim().to_lowercase();
        if needle.is_empty() {
            return vec![];
        }
        let mut out = rank(&self.apps, &needle, 6);
        out.extend(rank(&self.files, &needle, 40));
        out
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Ok(files) = self.incoming.try_recv() {
            self.files = files;
        }
        // برنامه‌هایی که میانبر ندارند (مثل برنامه‌های Store)
        if let Ok(list) = self.installed.try_recv() {
            let known: std::collections::HashSet<String> = self.apps.iter().map(|a| a.lower.clone()).collect();
            self.apps.extend(list.into_iter().filter(|a| !known.contains(&a.0.to_lowercase())).map(|(name, target)| entry(name, target, "App", Icon::App)));
            self.apps.sort_by_key(|a| (a.detail != "App", a.lower.clone()));
        }
        let pal = self.theme.pal.clone();
        let size = self.theme.set.font;
        // با رفتن تمرکز به جای دیگر بسته می‌شود
        let focused = ctx.input(|i| i.viewport().focused);
        if focused == Some(true) {
            self.had_focus = true;
        } else if self.had_focus && focused == Some(false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.opened.elapsed() < Duration::from_secs(2) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let results = self.results();
        let (escape, enter, up, down) = ctx.input_mut(|i| {
            let none = egui::Modifiers::NONE;
            (i.consume_key(none, Key::Escape), i.consume_key(none, Key::Enter), i.consume_key(none, Key::ArrowUp), i.consume_key(none, Key::ArrowDown))
        });
        if escape {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.selected = if down { self.selected + 1 } else if up { self.selected.saturating_sub(1) } else { self.selected }.min(results.len().saturating_sub(1));
        if enter {
            if let Some(e) = results.get(self.selected) {
                self.launch(ui, e);
            }
        }

        let frame = egui::Frame::new().fill(pal.side).stroke(Stroke::new(1.0, pal.line)).inner_margin(16);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let hint = self.theme.t("Search apps, files and settings", "جست‌وجوی برنامه، فایل و تنظیمات");
            let r = ui.add_sized([ui.available_width(), 38.0], egui::TextEdit::singleline(&mut self.query).hint_text(text::job(hint, size, pal.dim)).align(egui::Align2::LEFT_CENTER));
            r.request_focus();
            if r.changed() {
                self.selected = 0;
            }
            ui.add_space(8.0);
            let bottom = 44.0;
            let height = ui.available_height() - bottom;
            egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink(false).show(ui, |ui| {
                if self.query.trim().is_empty() {
                    let grid: Vec<Entry> = self.pinned.iter().chain(self.apps.iter().filter(|a| a.detail == "App")).take(200).cloned().collect();
                    let columns = 5;
                    let width = (ui.available_width() - 4.0 * ui.spacing().item_spacing.x) / columns as f32;
                    for row in grid.chunks(columns) {
                        ui.horizontal(|ui| {
                            for e in row {
                                let (rect, r) = ui.allocate_exact_size(vec2(width, 84.0), Sense::click());
                                if ui.is_rect_visible(rect) {
                                    if r.hovered() {
                                        ui.painter().rect_filled(rect, 8.0, pal.hover);
                                    }
                                    self.icon(ui, Rect::from_center_size(pos2(rect.center().x, rect.top() + 30.0), vec2(32.0, 32.0)), e);
                                    let mut job = text::job(&e.name, size - 2.0, pal.text);
                                    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 8.0);
                                    let galley = ui.painter().layout_job(job);
                                    ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 56.0), galley, pal.text);
                                }
                                if r.clicked() {
                                    self.launch(ui, e);
                                }
                            }
                        });
                    }
                } else if results.is_empty() {
                    ui.label(text::job(self.theme.t("Nothing found", "چیزی پیدا نشد"), size, pal.dim));
                } else {
                    for (n, e) in results.iter().enumerate() {
                        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                        if n == self.selected {
                            ui.painter().rect_filled(rect, 6.0, pal.hover);
                            ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, pal.accent.gamma_multiply(0.6)), StrokeKind::Inside);
                            r.scroll_to_me(None);
                        } else if r.hovered() {
                            ui.painter().rect_filled(rect, 6.0, pal.card);
                        }
                        if ui.is_rect_visible(rect) {
                            self.icon(ui, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(20.0, 20.0)), e);
                            let used = crate::ui::write(ui.painter(), pos2(rect.left() + 40.0, rect.center().y), &e.name, size, pal.text, rect.width() * 0.6);
                            let place = if e.detail == "File" || e.detail == "Folder" { std::path::Path::new(&e.target).parent().map(|p| p.display().to_string()).unwrap_or_default() } else { e.detail.to_owned() };
                            crate::ui::write(ui.painter(), pos2(rect.left() + 56.0 + used, rect.center().y), &place, size - 3.0, pal.dim, rect.width() - used - 70.0);
                        }
                        if r.clicked() {
                            self.launch(ui, e);
                        }
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(text::job(self.theme.t("Files", "فایل‌ها"), size, pal.text)).clicked() {
                    let _ = shared::launch(&[]);
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button(text::job("Task Manager", size, pal.text)).clicked() {
                    let _ = shared::launch(&["--tasks"]);
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button(text::job(self.theme.t("Windows Start", "Start ویندوز"), size, pal.text)).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    win::win_key(None);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // دو کلیک، تا اشتباهی خاموش نشود
                    let actions = [(self.theme.t("Shut down", "خاموش"), "/s"), (self.theme.t("Restart", "راه‌اندازی دوباره"), "/r")];
                    for (n, (name, flag)) in actions.into_iter().enumerate() {
                        let asking = self.confirm == Some(n);
                        let label = if asking { self.theme.t("Click again", "دوباره بزنید") } else { name };
                        if ui.button(text::job(label, size, if asking { pal.accent } else { pal.text })).clicked() {
                            if asking {
                                let mut command = std::process::Command::new("shutdown");
                                command.args([flag, "/t", "0"]);
                                #[cfg(windows)]
                                {
                                    use std::os::windows::process::CommandExt;
                                    command.creation_flags(0x0800_0000);
                                }
                                let _ = command.spawn();
                            }
                            self.confirm = (!asking).then_some(n);
                        }
                    }
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_start_with_the_query_come_first() {
        let list = vec![entry("My Chrome notes".into(), "a".into(), "File", Icon::File), entry("Chrome".into(), "b".into(), "App", Icon::App)];
        assert_eq!(rank(&list, "chro", 5)[0].name, "Chrome");
        assert_eq!(rank(&list, "notes chrome", 5).len(), 1);
    }
}
