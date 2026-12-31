//! رسم رابط کاربری.
use crate::{
    Action, App, Dialog, Filter, NameKind, Preview, Sort, Special, Undo,
    chrome::menu_item,
    fs_ops::{self, Entry},
    icons::{self, Icon},
    ops, text,
    theme::{self, Palette, human_size},
    win,
    winshell::Change,
};
use eframe::egui::{
    self, Color32, CornerRadius, Key, Modifiers, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    TextureOptions, Ui, UiBuilder, pos2, text::TextWrapping, vec2,
};
use std::{path::PathBuf, sync::atomic::Ordering::Relaxed};

/// متن تک‌خطی در `pos` (چپ، وسط)؛ اگر جا نشد با … کوتاه می‌شود.
pub fn write(p: &Painter, pos: Pos2, s: &str, size: f32, color: Color32, width: f32) -> f32 {
    let mut job = text::job(s, size, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(8.0));
    let g = p.layout_job(job);
    let w = g.size().x;
    p.galley(pos2(pos.x, pos.y - g.size().y / 2.0), g, color);
    w
}

fn centered(p: &Painter, center: Pos2, s: &str, size: f32, color: Color32, width: f32) {
    let mut job = text::job(s, size, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    let g = p.layout_job(job);
    p.galley(center - g.size() / 2.0, g, color);
}

pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, hint: &str, on: bool, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), sense);
    if on || (enabled && r.hovered()) {
        let fill = if on { pal.accent.gamma_multiply(0.22) } else { pal.hover };
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    }
    let color = if !enabled { pal.dim.gamma_multiply(0.45) } else if on { pal.accent } else { pal.text };
    icons::paint(ui.painter(), rect.shrink(7.0), icon, color);
    r.on_hover_text(text::job(hint, 13.0, Color32::PLACEHOLDER)).clicked() && enabled
}

fn display_name(e: &Entry, extensions: bool) -> String {
    if extensions || e.is_dir {
        return e.name.clone();
    }
    match e.path.file_stem() {
        Some(s) => s.to_string_lossy().into_owned(),
        None => e.name.clone(),
    }
}

fn folder_name(app: &App, path: &Option<PathBuf>) -> String {
    match path {
        None => app.t("Home", "خانه").into(),
        Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()),
    }
}

impl App {
    pub fn draw(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let pal = self.set.palette();
        self.drop_targets.clear();
        self.icon_budget = 4;
        icons::style(&self.ctx, self.set.outline_icons, self.set.stroke);
        let wall = self.paint_wallpaper(ui, &pal);
        let opacity = self.set.panel_opacity;
        let glass = move |c: Color32| if wall { c.gamma_multiply(opacity) } else { c };
        let gap = self.set.gap as i8;
        let bar = egui::Frame::new().fill(glass(pal.side)).inner_margin(egui::Margin::symmetric(gap + 2, 2));
        let plain = |name: &'static str| egui::Panel::top(name).frame(bar).show_separator_line(false);
        plain("titlebar").show(ui, |ui| self.title_bar(ui, &pal, actions));
        plain("navbar").show(ui, |ui| self.nav_bar(ui, &pal, actions));
        if self.set.sidebar {
            let panel = if self.set.sidebar_right { egui::Panel::right("side_r") } else { egui::Panel::left("side_l") };
            panel.frame(bar).show_separator_line(false).default_size(230.0).min_size(170.0).resizable(true).show(ui, |ui| self.sidebar(ui, &pal, actions));
        }
        let frame = egui::Frame::new().fill(glass(pal.side)).inner_margin(egui::Margin { left: 2, right: gap, top: 2, bottom: gap });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let outer = ui.available_rect_before_wrap();
            let radius = CornerRadius::same((self.set.radius + 2.0) as u8);
            ui.painter().rect_filled(outer, radius, glass(pal.bg));
            ui.painter().rect_stroke(outer, radius, Stroke::new(1.0, pal.line.gamma_multiply(0.6)), StrokeKind::Inside);
            let mut full = outer.shrink(self.set.gap);
            let special = self.panes[self.active].tab().special.clone();
            let page = matches!(special, Some(Special::Settings | Special::Trash)) && self.panes.len() == 1;
            let folder = self.panes[self.active].tab().path.is_some();
            if self.set.commandbar && folder && !page {
                let area = Rect::from_min_size(full.min, vec2(full.width(), 34.0));
                ui.scope_builder(UiBuilder::new().id_salt("commands").max_rect(area), |ui| self.command_bar(ui, &pal, actions));
                ui.painter().hline(outer.x_range(), area.bottom() + 3.0, Stroke::new(1.0, pal.line.gamma_multiply(0.6)));
                full.min.y = area.bottom() + 8.0;
            }
            if self.set.statusbar && !page {
                let area = Rect::from_min_max(pos2(full.left() + 4.0, full.bottom() - 22.0), full.max);
                ui.scope_builder(UiBuilder::new().id_salt("status").max_rect(area), |ui| self.status_bar(ui, &pal));
                full.max.y = area.top() - 4.0;
                ui.painter().hline(outer.x_range(), full.max.y, Stroke::new(1.0, pal.line.gamma_multiply(0.6)));
            }
            if self.set.filter_panel && folder && !page {
                let area = Rect::from_min_size(full.min, vec2(200.0, full.height()));
                ui.scope_builder(UiBuilder::new().id_salt("filters").max_rect(area), |ui| self.filter_panel(ui, &pal));
                ui.painter().vline(area.right() + 4.0, area.y_range(), Stroke::new(1.0, pal.line.gamma_multiply(0.6)));
                full.min.x = area.right() + 12.0;
            }
            if self.set.preview && !page {
                let width = (full.width() * 0.3).clamp(200.0, 340.0);
                let area = Rect::from_min_max(pos2(full.right() - width, full.top()), full.max);
                ui.scope_builder(UiBuilder::new().id_salt("preview").max_rect(area), |ui| {
                    ui.set_clip_rect(area);
                    self.preview_panel(ui, &pal)
                });
                ui.painter().vline(area.left() - 4.0, area.y_range(), Stroke::new(1.0, pal.line.gamma_multiply(0.6)));
                full.max.x = area.left() - 12.0;
            }
            let n = self.panes.len();
            let width = (full.width() - 12.0 * (n as f32 - 1.0)) / n as f32;
            for i in 0..n {
                let rect = Rect::from_min_size(pos2(full.left() + i as f32 * (width + 12.0), full.top()), vec2(width, full.height()));
                let pressed = ui.input(|s| s.pointer.any_pressed() && s.pointer.interact_pos().is_some_and(|p| rect.contains(p)));
                if pressed && self.dialog.is_none() && self.palette.is_none() {
                    self.active = i;
                }
                if (n > 1 && i == self.active) || self.set.borders {
                    let color = if n > 1 && i == self.active { pal.accent } else { pal.line };
                    ui.painter().rect_stroke(rect.expand(3.0), radius, Stroke::new(1.0, color), StrokeKind::Middle);
                }
                if let (Some(dir), None) = (self.panes[i].tab().path.clone(), &self.panes[i].tab().special) {
                    self.drop_targets.push((rect, dir));
                }
                ui.scope_builder(UiBuilder::new().id_salt(("pane", i)).max_rect(rect), |ui| {
                    ui.set_clip_rect(rect);
                    self.pane(ui, &pal, i, actions);
                });
            }
        });
        self.operations(&self.ctx.clone(), &pal);
        self.resize_edges(&self.ctx.clone());
        self.finish_drag(&pal);
        self.dialogs(&pal, actions);
    }

    fn command_button(&self, ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, on: bool, enabled: bool) -> Response {
        let mut job = text::job(label, self.set.font - 1.0, pal.text);
        job.wrap = TextWrapping::no_max_width();
        let galley = ui.painter().layout_job(job);
        let width = if label.is_empty() { 34.0 } else { galley.size().x + 40.0 };
        let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), if enabled { Sense::click() } else { Sense::hover() });
        if on || (enabled && r.hovered()) {
            ui.painter().rect_filled(rect, CornerRadius::same(self.set.radius as u8), if on { pal.accent.gamma_multiply(0.22) } else { pal.hover });
        }
        let color = if enabled { pal.text } else { pal.dim.gamma_multiply(0.45) };
        icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(16.0, 16.0)), icon, if on { pal.accent } else { color });
        if !label.is_empty() {
            ui.painter().galley_with_override_text_color(pos2(rect.left() + 32.0, rect.center().y - galley.size().y / 2.0), galley, color);
        }
        r
    }

    fn command_bar(&mut self, ui: &mut Ui, pal: &Palette, actions: &mut Vec<Action>) {
        let tab = self.panes[self.active].tab();
        let has = !tab.selected.is_empty();
        let pictures = tab.selected.iter().any(|p| ops::is_picture(p));
                let size = self.set.font;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let r = self.command_button(ui, pal, Icon::PlusCircle, self.t("New", "تازه"), false, true);
            egui::Popup::menu(&r).show(|ui| {
                if menu_item(ui, self.t("Folder  Ctrl+Shift+N", "پوشه"), false, size) {
                    actions.push(Action::NewFolder);
                }
                if menu_item(ui, self.t("File", "فایل"), false, size) {
                    actions.push(Action::NewFile);
                }
            });
            ui.separator();
            for (icon, hint, action, enabled) in [
                (Icon::Cut, self.t("Cut  Ctrl+X", "برش"), Action::Cut, has),
                (Icon::Copy, self.t("Copy  Ctrl+C", "کپی"), Action::Copy, has),
                (Icon::Paste, self.t("Paste  Ctrl+V", "چسباندن"), Action::Paste, true),
                (Icon::Edit, self.t("Rename  F2", "تغییر نام"), Action::Rename, has),
                (Icon::Trash, self.t("Delete  (Shift: permanently)", "حذف  (با Shift همیشگی)"), Action::Delete, has),
                (Icon::Undo, self.t("Undo  Ctrl+Z", "برگرداندن"), Action::Undo, true),
            ] {
                if icon_button(ui, pal, icon, hint, false, enabled) {
                    actions.push(action);
                }
            }
            if pictures {
                if icon_button(ui, pal, Icon::Refresh, self.t("Rotate (saves a copy)", "چرخاندن (نسخه‌ی تازه)"), false, true) {
                    actions.push(Action::Rotate(90));
                }
            }
            ui.separator();
            let r = self.command_button(ui, pal, Icon::Command, "", false, true);
            egui::Popup::menu(&r).show(|ui| {
                let mut items = vec![
                    (self.t("Folder sizes (treemap)", "حجم پوشه‌ها (نقشه)"), Action::Sizes),
                    (self.t("Find duplicates", "فایل‌های تکراری"), Action::Duplicates),
                    (self.t("Compare the two panes", "مقایسه‌ی دو پنل"), Action::Compare),
                    (self.t("New window  Ctrl+N", "پنجره‌ی تازه"), Action::NewWindow),
                    (self.t("Redo  Ctrl+Y", "انجام دوباره"), Action::Redo),
                    ("Task Manager", Action::Tool("--tasks")),
                    (self.t("Search apps and files", "جست‌وجوی برنامه و فایل"), Action::Tool("--search")),
                    (self.t("Start the Dock", "اجرای Dock"), Action::Tool("--dock")),
                    (self.t("Command palette", "پالت فرمان"), Action::Palette),
                ];
                if pictures {
                    items.push((self.t("Convert to PNG", "تبدیل به PNG"), Action::Convert("png")));
                    items.push((self.t("Convert to JPG", "تبدیل به JPG"), Action::Convert("jpg")));
                    items.push((self.t("Convert to BMP", "تبدیل به BMP"), Action::Convert("bmp")));
                }
                for (name, action) in items {
                    if menu_item(ui, name, false, size) {
                        actions.push(action);
                    }
                }
            });
            // سمت راست: فیلتر، مرتب‌سازی، نما، پنل‌ها
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
            if icon_button(ui, pal, Icon::Preview, self.t("Preview  Space", "پیش‌نمایش"), self.set.preview, true) {
                actions.push(Action::TogglePreview);
            }
            if icon_button(ui, pal, Icon::Split, self.t("Dual pane  F3", "دو پنل"), self.panes.len() > 1, true) {
                actions.push(Action::Split);
            }
            ui.separator();
            let view = self.set.view as usize;
            let r = self.command_button(ui, pal, [Icon::List, Icon::Grid, Icon::Menu, Icon::Split, Icon::Image][view.min(4)], "", false, true);
            egui::Popup::menu(&r).show(|ui| {
                for (n, name) in [self.t("Details", "جزئیات"), self.t("Grid", "کاشی"), self.t("List", "فهرست"), self.t("Columns", "ستونی"), self.t("Photos", "عکس‌ها")].into_iter().enumerate() {
                    if menu_item(ui, name, view == n, size) {
                        actions.push(Action::SetView(n as u8));
                    }
                }
            });
            let r = self.command_button(ui, pal, Icon::Sort, "", false, true);
            egui::Popup::menu(&r).show(|ui| {
                for (key, name) in [(Sort::Name, self.t("Name", "نام")), (Sort::Date, self.t("Modified", "تاریخ")), (Sort::Type, self.t("Type", "نوع")), (Sort::Size, self.t("Size", "حجم"))] {
                    if menu_item(ui, name, self.sort.0 == key, size) {
                        actions.push(Action::SortBy(key));
                    }
                }
                ui.separator();
                ui.label(text::job(self.t("Group by", "گروه‌بندی"), size - 2.0, pal.dim));
                for (n, name) in [self.t("None", "بدون گروه"), self.t("Type", "نوع"), self.t("Date", "تاریخ"), self.t("Size", "حجم")].into_iter().enumerate() {
                    if menu_item(ui, name, self.set.group as usize == n, size) {
                        actions.push(Action::SetGroup(n as u8));
                    }
                }
            });
            let filtering = self.panes[self.active].tab().refine != Filter::default();
            if icon_button(ui, pal, Icon::Filter, self.t("Filter", "فیلتر"), self.set.filter_panel || filtering, true) {
                self.set.filter_panel = !self.set.filter_panel;
            }
            });
        });
    }

    /// پنل فیلتر؛ تا وقتی بسته نشود باز می‌ماند.
    fn filter_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let size = self.set.font - 1.0;
        let tags: Vec<(Color32, String)> = (0..self.set.tag_defs.len()).map(|n| (self.set.tag_color(n), self.set.tag_name(n))).collect();
        let mut f = self.panes[self.active].tab().refine.clone();
        egui::ScrollArea::vertical().id_salt("filter-scroll").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let heading = |ui: &mut Ui, s: &str| {
                ui.add_space(8.0);
                ui.label(text::job(s, size - 1.0, pal.dim));
            };
            let option = |ui: &mut Ui, on: bool, s: &str| ui.add(egui::Button::selectable(on, text::job(s, size, pal.text)).min_size(vec2(170.0, 22.0))).clicked();
            heading(ui, self.t("Type", "نوع"));
            for (n, (en, fa)) in ops::KINDS.iter().enumerate() {
                if option(ui, f.kind == n as u8, self.t(en, fa)) {
                    f.kind = n as u8;
                }
            }
            heading(ui, self.t("Modified", "تاریخ"));
            for (n, (en, fa)) in ops::DATES.iter().enumerate() {
                if option(ui, f.date == n as u8, self.t(en, fa)) {
                    f.date = n as u8;
                }
            }
            heading(ui, self.t("Size", "حجم"));
            for (n, (en, fa)) in ops::SIZES.iter().enumerate() {
                if option(ui, f.size == n as u8, self.t(en, fa)) {
                    f.size = n as u8;
                }
            }
            heading(ui, self.t("Extensions", "پسوندها"));
            ui.add(egui::TextEdit::singleline(&mut f.ext).hint_text("pdf, tar.gz").desired_width(170.0));
            heading(ui, self.t("Tag", "تگ"));
            for (n, (color, name)) in tags.iter().enumerate() {
                let on = f.tag == Some(n);
                if ui.add(egui::Button::selectable(on, text::job(name, size, *color)).min_size(vec2(170.0, 22.0))).clicked() {
                    f.tag = (!on).then_some(n);
                }
            }
            ui.add_space(10.0);
            if ui.button(text::job(self.t("Clear filters", "پاک کردن فیلترها"), size, pal.text)).clicked() {
                f = Filter::default();
            }
        });
        let tab = self.panes[self.active].tab_mut();
        if f != tab.refine {
            tab.refine = f;
            tab.dirty = true;
        }
    }

    fn paint_wallpaper(&mut self, ui: &mut Ui, pal: &Palette) -> bool {
        if self.wallpaper.0 != self.set.wallpaper {
            let texture = crate::load_image(std::path::Path::new(&self.set.wallpaper), 2560)
                .map(|(image, ..)| self.ctx.load_texture("wallpaper", image, egui::TextureOptions::LINEAR));
            self.wallpaper = (self.set.wallpaper.clone(), texture);
        }
        let Some(texture) = &self.wallpaper.1 else { return false };
        let screen = ui.max_rect();
        let size = texture.resolution_vec2();
        // پر کردن کل پنجره بدون کشیدگی
        let k = (screen.width() / size.x).max(screen.height() / size.y);
        let shown = screen.size() / (size * k);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
        ui.painter().rect_filled(screen, 0.0, pal.bg);
        ui.painter().image(texture.id(), screen, uv, Color32::WHITE.gamma_multiply(self.set.wall_opacity));
        true
    }

    /// رها کردن فایل‌های کشیده‌شده روی پوشه، درایو یا پنل دیگر.
    fn finish_drag(&mut self, pal: &Palette) {
        if self.drag.is_empty() {
            return;
        }
        // نشانگر از برنامه بیرون رفت: کشیدن را به خود ویندوز می‌سپاریم تا روی دسکتاپ و برنامه‌های دیگر رها شود
        if win::mouse_down() && win::outside_app() {
            let paths = std::mem::take(&mut self.drag);
            if win::drag_out("FM", &paths) {
                for i in 0..self.panes.len() {
                    self.reload(i);
                }
            }
            return;
        }
        let (pos, down, ctrl, escape) = self.ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down(), i.modifiers.command, i.key_pressed(Key::Escape)));
        if escape {
            self.drag.clear();
            return;
        }
        let target = pos.and_then(|p| self.drop_targets.iter().rev().find(|(r, _)| r.contains(p)).map(|t| t.1.clone()));
        let useful = target.filter(|t| !self.drag.iter().any(|d| d == t) && self.drag.iter().any(|d| d.parent() != Some(t)));
        if down {
            if let Some(p) = pos {
                let verb = if ctrl { self.t("Copy", "کپی") } else { self.t("Move", "انتقال") };
                let mut label = format!("{verb} {}", self.drag.len());
                if let Some(t) = &useful {
                    label += &format!(" → {}", folder_name(self, &Some(t.clone())));
                }
                let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag"));
                let painter = self.ctx.layer_painter(layer);
                let job = text::job(&label, self.set.font, pal.text);
                let galley = painter.layout_job(job);
                let rect = Rect::from_min_size(p + vec2(14.0, 12.0), galley.size() + vec2(16.0, 10.0));
                painter.rect_filled(rect, 6.0, pal.card);
                painter.rect_stroke(rect, 6.0, Stroke::new(1.0, pal.accent), StrokeKind::Outside);
                painter.galley(rect.min + vec2(8.0, 5.0), galley, pal.text);
            }
            self.ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        let paths = std::mem::take(&mut self.drag);
        if let Some(dir) = useful {
            self.transfer(paths, dir, !ctrl);
        }
    }

    fn pane(&mut self, ui: &mut Ui, pal: &Palette, i: usize, actions: &mut Vec<Action>) {
        // تب‌های پنل اول در نوار عنوان‌اند
        if i > 0 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                self.tab_strip(ui, pal, i, 30.0, actions);
            });
        }
        if self.panes.len() > 1 {
            let (icon, title) = self.tab_title(i, self.panes[i].current);
            let path = self.panes[i].tab().path.as_ref().map_or(title, |p| p.display().to_string());
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(13.0, 13.0)), icon, pal.dim);
            write(ui.painter(), pos2(rect.left() + 24.0, rect.center().y), &path, self.set.font - 2.0, pal.dim, rect.width() - 30.0);
        }
        let special = self.panes[i].tab().special.clone();
        match &special {
            Some(Special::Settings) => return self.settings_page(ui, pal, actions),
            Some(Special::Trash) => return self.trash_view(ui, pal),
            _ => {}
        }
        if let Some(special) = &special {
            let title = match special {
                Special::Search(q) => format!("{}: {q}", self.t("Search results", "نتایج جست‌وجو")),
                Special::Sizes => self.t("Space used, largest first", "حجم‌ها، از بزرگ به کوچک").into(),
                Special::Duplicates => self.t("Duplicate files (same content)", "فایل‌های تکراری (محتوای یکسان)").into(),
                Special::Tag(n) => format!("{}: {}", self.t("Tag", "تگ"), self.set.tag_name(*n)),
                Special::Settings | Special::Trash => String::new(),
            };
            ui.horizontal(|ui| {
                ui.label(text::job(&title, self.set.font, pal.accent));
                if self.panes[i].tab().loading != 0 {
                    ui.spinner();
                }
                if icon_button(ui, pal, Icon::Close, self.t("Back to folder", "بازگشت به پوشه"), false, true) {
                    let tab = self.panes[i].tab_mut();
                    tab.filter.clear();
                    actions.push(Action::Go(tab.path.clone()));
                }
            });
        }
        if self.panes[i].tab().path.is_none() {
            return self.home(ui, pal, actions);
        }
        if special == Some(Special::Sizes) && self.panes[i].tab().loading == 0 {
            self.treemap(ui, pal, i, actions);
        }
        if self.set.view == 3.0 && special.is_none() {
            self.column_view(ui, pal, i, actions);
        } else {
            self.files(ui, pal, i, actions);
        }
    }

    pub fn breadcrumbs(&mut self, ui: &mut Ui, pal: &Palette, i: usize, actions: &mut Vec<Action>) {
        if let Some(mut address) = self.panes[i].address.take() {
            let r = ui.add(egui::TextEdit::singleline(&mut address).desired_width(f32::INFINITY));
            if r.lost_focus() {
                if ui.input(|s| s.key_pressed(Key::Enter)) {
                    actions.push(Action::Go(Some(PathBuf::from(address.trim().trim_matches('"')))));
                }
            } else {
                r.request_focus();
                self.panes[i].address = Some(address);
            }
            return;
        }
        ui.spacing_mut().item_spacing.x = 6.0;
        if icon_button(ui, pal, Icon::Home, self.t("Home", "خانه"), false, true) {
            actions.push(Action::Go(None));
        }
        icons::paint(ui.painter(), Rect::from_center_size(ui.cursor().left_center() + vec2(6.0, 0.0), vec2(10.0, 10.0)), Icon::ChevronRight, pal.dim);
        ui.add_space(14.0);
        let tab = self.panes[i].tab();
        let page = matches!(tab.special, Some(Special::Settings | Special::Trash));
        let Some(path) = tab.path.clone().filter(|_| !page) else {
            let title = self.tab_title(i, self.panes[i].current).1;
            ui.label(text::job(&title, self.set.font + 1.0, pal.text));
            return;
        };
        let mut parts: Vec<PathBuf> = path.ancestors().map(PathBuf::from).collect();
        parts.reverse();
        // اگر جا نیست، فقط انتهای مسیر
        let mut used = 0.0;
        let max = ui.available_width() - 60.0;
        let mut first = parts.len();
        while first > 0 {
            let name = folder_name(self, &Some(parts[first - 1].clone()));
            used += name.chars().count() as f32 * self.set.font * 0.6 + 26.0;
            if used > max && first < parts.len() {
                break;
            }
            first -= 1;
        }
        ui.spacing_mut().item_spacing.x = 4.0;
        if first > 0 {
            ui.label(text::job("…", self.set.font, pal.dim));
        }
        for (n, part) in parts.iter().enumerate().skip(first) {
            if n > first {
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 20.0), Sense::hover());
                icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(10.0, 10.0)), Icon::ChevronRight, pal.dim);
            }
            let name = folder_name(self, &Some(part.clone()));
            let name = if name.ends_with('\\') { name.trim_end_matches('\\').to_string() } else { name };
            if ui.add(egui::Button::new(text::job(&name, self.set.font, pal.text)).frame(false)).clicked() {
                actions.push(Action::Go(Some(part.clone())));
            }
        }
        let rest = vec2(ui.available_width().max(20.0), 26.0);
        if ui.allocate_exact_size(rest, Sense::click()).1.on_hover_text("Ctrl+L").clicked() {
            self.panes[i].address = Some(path.display().to_string());
        }
    }

    fn home(&mut self, ui: &mut Ui, pal: &Palette, actions: &mut Vec<Action>) {
        egui::ScrollArea::vertical().id_salt("home").auto_shrink(false).show(ui, |ui| {
            let title = |ui: &mut Ui, s: &str| {
                ui.add_space(14.0);
                ui.label(text::job(s, self.set.font + 4.0, pal.text));
                ui.add_space(4.0);
            };
            let radius = CornerRadius::same(self.set.radius as u8);
            let card = |ui: &mut Ui, size: egui::Vec2| {
                let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                ui.painter().rect_filled(rect, radius, if r.hovered() { pal.hover } else { pal.card });
                ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, pal.line), StrokeKind::Inside);
                (rect, r)
            };
            title(ui, self.t("Quick access", "دسترسی سریع"));
            ui.horizontal_wrapped(|ui| {
                let pinned = self.set.pinned.iter().map(|p| (Icon::Folder, folder_name(self, &Some(p.clone())), p));
                let places = self.places.iter().map(|(i, en, fa, p)| (*i, self.t(en, fa).to_string(), p));
                for (icon, name, path) in places.chain(pinned) {
                    let (rect, r) = card(ui, vec2(140.0, 92.0));
                    let color = if icon == Icon::Folder { pal.folder } else { pal.accent };
                    icons::paint(ui.painter(), Rect::from_min_size(rect.min + vec2(14.0, 14.0), vec2(30.0, 30.0)), icon, color);
                    write(ui.painter(), pos2(rect.left() + 14.0, rect.bottom() - 22.0), &name, self.set.font, pal.text, 112.0);
                    if r.clicked() {
                        actions.push(Action::Go(Some(path.clone())));
                    }
                    if r.middle_clicked() {
                        actions.push(Action::NewTab(Some(path.clone())));
                    }
                }
            });
            title(ui, self.t("Drives", "درایوها"));
            ui.horizontal_wrapped(|ui| {
                for (path, space) in &self.drives {
                    let (rect, r) = card(ui, vec2(290.0, 84.0));
                    icons::paint(ui.painter(), Rect::from_min_size(rect.min + vec2(14.0, 24.0), vec2(36.0, 36.0)), Icon::Drive, pal.accent);
                    let x = rect.left() + 64.0;
                    write(ui.painter(), pos2(x, rect.top() + 20.0), &path.display().to_string(), self.set.font + 1.0, pal.text, 200.0);
                    if let Some((free, total)) = space {
                        usage_bar(ui.painter(), pal, Rect::from_min_size(pos2(x, rect.top() + 38.0), vec2(210.0, 7.0)), *free, *total);
                        let info = format!("{} {} / {}", human_size(*free), self.t("free", "خالی"), human_size(*total));
                        write(ui.painter(), pos2(x, rect.top() + 62.0), &info, self.set.font - 2.0, pal.dim, 210.0);
                    }
                    if r.clicked() {
                        actions.push(Action::Go(Some(path.clone())));
                    }
                }
            });
        });
    }

    fn files(&mut self, ui: &mut Ui, pal: &Palette, i: usize, actions: &mut Vec<Action>) {
        let sizes = self.panes[i].tab().special == Some(Special::Sizes);
        let view = if sizes { 0 } else { self.set.view as u8 };
        // ۱ کاشی و ۴ عکس: خانه‌ای؛ ۲ فهرست فشرده
        let grid = view == 1 || view == 4;
        let compact = view == 2;
        let tile = if view == 4 { self.set.tile * 1.8 } else { self.set.tile };
        let width = ui.available_width();
        let results = !compact && matches!(self.panes[i].tab().special, Some(Special::Search(_) | Special::Duplicates | Special::Tag(_)));
        // ستون‌ها از راست: حجم، نوع، تاریخ
        let size_w = if self.set.col_size && !compact { 90.0 } else { 0.0 };
        let date_w = if self.set.col_date && !compact && width > 440.0 { 150.0 } else { 0.0 };
        let type_w = if self.set.col_type && !compact && width > 620.0 { 70.0 } else { 0.0 };
        let git = self.panes[i].tab().path.as_ref().filter(|_| self.set.git).and_then(|p| self.git.get(p)).cloned().unwrap_or_default();
        if !grid && !compact {
            let (head, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
            let mut x = head.right() - 10.0;
            let columns = [
                (Sort::Size, self.t("Size", "حجم"), size_w),
                (Sort::Type, self.t("Type", "نوع"), type_w),
                (Sort::Date, self.t("Modified", "تاریخ"), date_w),
                (Sort::Name, self.t("Name", "نام"), 0.0),
            ];
            for (key, label, w) in columns {
                if w == 0.0 && key != Sort::Name {
                    continue;
                }
                let rect = if key == Sort::Name {
                    Rect::from_min_max(head.min, pos2(x, head.bottom()))
                } else {
                    x -= w;
                    Rect::from_min_size(pos2(x, head.top()), vec2(w, head.height()))
                };
                let r = ui.interact(rect, ui.scope_id().with(label), Sense::click());
                let on = self.sort.0 == key;
                let start = rect.left() + if key == Sort::Name { 40.0 } else { 0.0 };
                let used = write(ui.painter(), pos2(start, rect.center().y), label, self.set.font - 1.0, if on { pal.text } else { pal.dim }, rect.width());
                if on {
                    let c = pos2(start + used + 9.0, rect.center().y);
                    let d = if self.sort.1 { -3.0 } else { 3.0 };
                    ui.painter().add(egui::Shape::line(vec![c + vec2(-4.0, -d / 2.0), c + vec2(0.0, d / 2.0), c + vec2(4.0, -d / 2.0)], Stroke::new(1.5, pal.accent)));
                }
                if r.clicked() {
                    actions.push(Action::SortBy(key));
                }
            }
            ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, pal.line));
        }

        let count = self.panes[i].tab().view.len();
        if count == 0 {
            let msg = if self.panes[i].tab().loading != 0 { self.t("Loading…", "در حال بارگذاری…") } else { self.t("Nothing here", "چیزی اینجا نیست") };
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(text::job(msg, self.set.font + 2.0, pal.dim)));
        }
        let columns = if grid { ((width - 12.0) / tile).floor().max(1.0) as usize } else if compact { (width / 250.0).floor().max(1.0) as usize } else { 1 };
        let row_h = if grid { tile + self.set.font } else { self.set.row + 4.0 };
        // هر ردیف یا سرگروه است یا چند مورد پشت سر هم
        let groups = self.panes[i].tab().groups.clone();
        let mut layout: Vec<Result<(usize, usize), usize>> = vec![];
        if groups.is_empty() {
            layout.extend((0..count).step_by(columns).map(|a| Ok((a, (a + columns).min(count)))));
        } else {
            for (g, group) in groups.iter().enumerate() {
                layout.push(Err(g));
                let end = groups.get(g + 1).map_or(count, |n| n.1);
                layout.extend((group.1..end).step_by(columns).map(|a| Ok((a, (a + columns).min(end)))));
            }
        }
        // سرگروه‌ها کوتاه‌ترند، پس جای هر ردیف را خودمان حساب می‌کنیم
        let height_of = |r: &Result<(usize, usize), usize>| if r.is_ok() { row_h } else { 34.0 };
        let mut tops = Vec::with_capacity(layout.len() + 1);
        let mut total = 0.0;
        for r in &layout {
            tops.push(total);
            total += height_of(r);
        }
        tops.push(total);
        let largest = self.panes[i].tab().entries.iter().map(|e| e.size).max().unwrap_or(0).max(1);
        let sizes_view = sizes;

        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let id = self.panes[i].tab().id;
        let source = egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..egui::scroll_area::ScrollSource::ALL };
        let mut area = egui::ScrollArea::vertical().id_salt(("files", id)).auto_shrink(false).scroll_source(source);
        if let Some(n) = self.panes[i].tab_mut().scroll_to.take() {
            let row = layout.iter().position(|r| matches!(r, Ok((a, b)) if (*a..*b).contains(&n))).unwrap_or(0);
            let y = tops[row] - ui.available_height() / 2.0;
            area = area.vertical_scroll_offset(y.max(0.0));
        }
        let modifiers = ui.input(|s| s.modifiers);
        let press = ui.input(|s| s.pointer.press_origin());
        let item_rect = move |line: Rect, col: usize| {
            if grid {
                Rect::from_min_size(pos2(line.left() + col as f32 * tile, line.top()), vec2(tile, row_h)).shrink(3.0)
            } else if compact {
                let w = line.width() / columns as f32;
                Rect::from_min_size(pos2(line.left() + col as f32 * w, line.top()), vec2(w - 6.0, row_h))
            } else {
                line.shrink2(vec2(2.0, 0.5))
            }
        };
        let mut band_from = None;
        // فقط ردیف‌های دیده‌شده رسم می‌شوند
        let background = area.show_viewport(ui, |ui, visible| {
            ui.set_height(total);
            let origin = ui.max_rect().min;
            let width = ui.available_width();
            // هنگام کشیدن کادر، بیرون از بالا یا پایین فهرست خودش پیمایش می‌کند
            if self.band.as_ref().is_some_and(|b| b.0 == i) && let Some(p) = ui.input(|s| s.pointer.latest_pos()) {
                let view = ui.clip_rect();
                let speed = (view.top() - p.y).max(0.0) - (p.y - view.bottom()).max(0.0);
                if speed != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, speed.clamp(-40.0, 40.0) * 0.5));
                }
            }
            // فاصله‌ی بین کاشی‌ها: شروع کادر انتخاب (ردیف‌ها روی این قرار می‌گیرند)
            let gaps = ui.interact(ui.clip_rect(), ui.scope_id().with(("band", id)), Sense::click_and_drag());
            if gaps.drag_started_by(egui::PointerButton::Primary) {
                band_from = press.map(|p| (p - origin).to_pos2());
            }
            let first = tops.partition_point(|&y| y <= visible.min.y).saturating_sub(1);
            for row in first..layout.len() {
                if tops[row] > visible.max.y {
                    break;
                }
                let line = Rect::from_min_size(origin + vec2(0.0, tops[row]), vec2(width, height_of(&layout[row])));
                let (from, to) = match layout[row] {
                    Ok(items) => items,
                    Err(g) => {
                        let (name, _, total) = &groups[g];
                        let r = ui.interact(line, ui.scope_id().with(("group", g)), Sense::click());
                        let folded = self.collapsed.contains(name);
                        icons::paint(ui.painter(), Rect::from_center_size(pos2(line.left() + 10.0, line.center().y), vec2(11.0, 11.0)), if folded { Icon::ChevronRight } else { Icon::ChevronDown }, pal.accent);
                        let used = write(ui.painter(), pos2(line.left() + 24.0, line.center().y), name, self.set.font, pal.accent, line.width() - 90.0);
                        write(ui.painter(), pos2(line.left() + 32.0 + used, line.center().y), &total.to_string(), self.set.font - 2.0, pal.dim, 60.0);
                        ui.painter().hline(line.left() + 80.0 + used..=line.right() - 8.0, line.center().y, Stroke::new(1.0, pal.line.gamma_multiply(0.7)));
                        if r.clicked() {
                            if !self.collapsed.remove(name) {
                                self.collapsed.insert(name.clone());
                            }
                            self.mark_dirty();
                        }
                        continue;
                    }
                };
                for n in from..to {
                    let col = n - from;
                    let tab = self.panes[i].tab();
                    let e = tab.entries[tab.view[n]].clone();
                    let selected = tab.selected.contains(&e.path);
                    let rect = item_rect(line, col);
                    // از این نقطه به بعد، کشیدن یعنی کادر انتخاب نه جابه‌جایی فایل
                    // در نمای کاشی، لبه‌ی دو طرف کاشی هم جای شروع کادر است
                    let mut grip = if grid { rect.right() - 16.0 } else { rect.right() };
                    let edge = if grid { rect.left() + 16.0 } else { f32::NEG_INFINITY };
                    let r = ui.interact(rect, ui.scope_id().with((id, n)), Sense::click_and_drag());
                    if e.is_dir {
                        self.drop_targets.push((rect.intersect(ui.clip_rect()), e.path.clone()));
                    }
                    let tag = self.set.tag_of(&e.path).map(|t| self.set.tag_color(t));
                    let mark = git.get(&e.name).copied();
                    if self.set.borders && grid {
                        ui.painter().rect_stroke(rect, CornerRadius::same(self.set.radius as u8), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                    }
                    let radius = CornerRadius::same(self.set.radius as u8);
                    if selected {
                        ui.painter().rect_filled(rect, radius, pal.accent.gamma_multiply(0.2));
                        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, pal.accent.gamma_multiply(0.7)), StrokeKind::Inside);
                    } else if r.hovered() {
                        ui.painter().rect_filled(rect, radius, pal.hover);
                    } else if self.set.stripes && !grid && n % 2 == 1 {
                        ui.painter().rect_filled(rect, radius, pal.card);
                    }
                    let text_color = if e.hidden { pal.dim } else { pal.text };
                    let name = display_name(&e, self.set.extensions);
                    if grid {
                        let area = Rect::from_center_size(pos2(rect.center().x, rect.top() + (tile - 26.0) / 2.0), vec2(tile - 30.0, tile - 36.0));
                        let mut drawn = false;
                        if matches!(e.ext().as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "ico") {
                            self.request_thumb(&e.path);
                            if let Some(Some(t)) = self.thumbs.get(&e.path) {
                                let s = t.resolution_vec2();
                                let k = (area.width() / s.x).min(area.height() / s.y);
                                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                                ui.painter().image(t.id(), Rect::from_center_size(area.center(), s * k), uv, Color32::WHITE);
                                drawn = true;
                            }
                        }
                        if !drawn {
                            let side = area.height().min(area.width());
                            self.file_icon(ui, Rect::from_center_size(area.center(), vec2(side, side) * 0.85), &e, true);
                        }
                        centered(ui.painter(), pos2(rect.center().x, rect.bottom() - self.set.font), &name, self.set.font - 1.0, text_color, rect.width() - 8.0);
                        if let Some(color) = tag {
                            ui.painter().circle_filled(rect.right_top() + vec2(-10.0, 10.0), 5.0, color);
                        }
                    } else {
                        let mid = rect.center().y;
                        if sizes_view {
                            let w = (rect.width() - 8.0) * (e.size as f32 / largest as f32);
                            ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(4.0, 3.0), vec2(w, rect.height() - 6.0)), 4.0, pal.accent.gamma_multiply(0.14));
                        }
                        let side = self.set.icon.min(rect.height() - 4.0);
                        self.file_icon(ui, Rect::from_center_size(pos2(rect.left() + 8.0 + self.set.icon / 2.0, mid), vec2(side, side)), &e, false);
                        let mut x = rect.right() - 10.0 - size_w;
                        if size_w > 0.0 && (!e.is_dir || sizes_view) {
                            write(ui.painter(), pos2(x, mid), &human_size(e.size), self.set.font - 1.0, pal.dim, size_w);
                        }
                        if type_w > 0.0 {
                            x -= type_w;
                            let kind = if e.is_dir { self.t("Folder", "پوشه").to_string() } else { e.ext().to_uppercase() };
                            write(ui.painter(), pos2(x, mid), &kind, self.set.font - 1.0, pal.dim, type_w - 8.0);
                        }
                        if date_w > 0.0 {
                            x -= date_w;
                            write(ui.painter(), pos2(x, mid), &theme::date(e.modified, self.set.jalali), self.set.font - 1.0, pal.dim, date_w - 8.0);
                        }
                        let start = rect.left() + self.set.icon + 22.0;
                        if let Some(mark) = mark {
                            x -= 24.0;
                            let color = match mark { '?' => Color32::from_rgb(34, 197, 94), 'D' => Color32::from_rgb(239, 68, 68), _ => Color32::from_rgb(234, 179, 8) };
                            write(ui.painter(), pos2(x, mid), &mark.to_string(), self.set.font, color, 20.0);
                        }
                        if let Some(color) = tag {
                            x -= 18.0;
                            ui.painter().circle_filled(pos2(x + 6.0, mid), 5.0, color);
                        }
                        let room = x - start - 8.0;
                        let used = write(ui.painter(), pos2(start, mid), &name, self.set.font, text_color, room);
                        grip = start + used + 16.0;
                        if results && room - used > 60.0 {
                            let parent = e.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                            write(ui.painter(), pos2(start + 12.0 + used, mid), &parent, self.set.font - 3.0, pal.dim, room - used - 12.0);
                        }
                    }
                    if !selected && r.drag_started_by(egui::PointerButton::Primary) && press.is_some_and(|p| p.x > grip || p.x < edge) {
                        band_from = press.map(|p| (p - origin).to_pos2());
                    } else {
                        self.row_events(&r, i, n, &e, modifiers, actions);
                    }
                }
            }
        });

        // کلیک راست یا کلیک روی فضای خالی زیر فایل‌ها
        let inner = background.inner_rect;
        let top = (inner.top() + total - background.state.clamped_offset().y).clamp(inner.top(), inner.bottom());
        let empty = ui.interact(Rect::from_min_max(pos2(inner.left(), top), inner.max), ui.scope_id().with("empty"), Sense::click_and_drag());
        // مبدأ محتوا روی صفحه؛ کادر با پیمایش هم سر جایش می‌ماند
        let origin = inner.min - vec2(0.0, background.state.clamped_offset().y);
        if empty.drag_started_by(egui::PointerButton::Primary) {
            band_from = press.map(|p| (p - origin).to_pos2());
        }
        if let (Some(start), None) = (band_from, &self.band) {
            let tab = self.panes[i].tab_mut();
            let base = if modifiers.command || modifiers.shift { tab.selected.clone() } else { Default::default() };
            self.band = Some((i, start, base));
            ui.ctx().memory_mut(|m| {
                if let Some(focused) = m.focused() {
                    m.surrender_focus(focused);
                }
            });
        }
        if let Some((pane, start, base)) = &self.band && *pane == i {
            let (down, pointer, escape) = ui.input(|s| (s.pointer.primary_down(), s.pointer.latest_pos(), s.key_pressed(Key::Escape)));
            match pointer {
                Some(p) if down && !escape => {
                    let area = Rect::from_two_pos(*start, (p - origin).to_pos2());
                    let mut chosen = base.clone();
                    let tab = self.panes[i].tab();
                    for (row, entry) in layout.iter().enumerate() {
                        let Ok((from, to)) = *entry else { continue };
                        if tops[row] > area.bottom() || tops[row + 1] < area.top() {
                            continue;
                        }
                        let line = Rect::from_min_size(pos2(0.0, tops[row]), vec2(inner.width(), row_h));
                        for n in from..to {
                            if item_rect(line, n - from).intersects(area) {
                                chosen.insert(tab.entries[tab.view[n]].path.clone());
                            }
                        }
                    }
                    self.panes[i].tab_mut().selected = chosen;
                    let shown = area.translate(origin.to_vec2()).intersect(inner);
                    let painter = ui.painter().with_clip_rect(inner);
                    painter.rect_filled(shown, 2.0, pal.accent.gamma_multiply(0.18));
                    painter.rect_stroke(shown, 2.0, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
                }
                _ => self.band = None,
            }
        }
        if empty.clicked() {
            self.panes[i].tab_mut().selected.clear();
        }
        let size = self.set.font;
        empty.context_menu(|ui| {
            for (label, action) in [
                (self.t("Paste", "چسباندن"), Action::Paste),
                (self.t("Undo", "برگرداندن"), Action::Undo),
                (self.t("Redo", "انجام دوباره"), Action::Redo),
                (self.t("Select all", "انتخاب همه"), Action::SelectAll),
                (self.t("New folder", "پوشه‌ی جدید"), Action::NewFolder),
                (self.t("New file", "فایل جدید"), Action::NewFile),
                (self.t("Open terminal here", "باز کردن ترمینال"), Action::Terminal),
                (self.t("Analyze space", "تحلیل فضا"), Action::Sizes),
                (self.t("Find duplicates", "فایل‌های تکراری"), Action::Duplicates),
                (self.t("Refresh", "تازه‌سازی"), Action::Refresh),
            ] {
                if ui.button(text::job(label, size, Color32::PLACEHOLDER)).clicked() {
                    actions.push(action);
                    ui.close();
                }
            }
        });
    }

    pub fn row_events(&mut self, r: &Response, i: usize, n: usize, e: &Entry, modifiers: Modifiers, actions: &mut Vec<Action>) {
        let two = self.panes.len() > 1;
        let archive = self.in_archive();
        let tab = self.panes[i].tab_mut();
        if r.drag_started_by(egui::PointerButton::Primary) && !archive {
            if !tab.selected.contains(&e.path) {
                tab.selected = [e.path.clone()].into();
                tab.cursor = n;
                tab.anchor = n;
            }
            self.drag = tab.view.iter().map(|&x| &tab.entries[x].path).filter(|p| tab.selected.contains(*p)).cloned().collect();
        }
        if r.clicked() {
            if modifiers.shift {
                let a = tab.anchor.min(tab.view.len() - 1);
                tab.selected = tab.view[a.min(n)..=a.max(n)].iter().map(|&x| tab.entries[x].path.clone()).collect();
            } else {
                if !modifiers.command {
                    tab.selected.clear();
                    tab.selected.insert(e.path.clone());
                } else if !tab.selected.remove(&e.path) {
                    tab.selected.insert(e.path.clone());
                }
                tab.anchor = n;
            }
            tab.cursor = n;
        }
        if r.double_clicked() {
            // Ctrl + دوبار کلیک: پوشه در پنل دیگر
            if modifiers.command && e.is_dir {
                actions.push(Action::OpenOther(e.path.clone()));
            } else {
                actions.push(Action::Open(e.path.clone()));
            }
        }
        if r.middle_clicked() && e.is_dir {
            actions.push(Action::NewTab(Some(e.path.clone())));
        }
        if r.secondary_clicked() && !tab.selected.contains(&e.path) {
            tab.selected = [e.path.clone()].into();
            tab.cursor = n;
            tab.anchor = n;
        }
        r.context_menu(|ui| {
            let mut items = vec![(self.t("Open", "باز کردن"), Action::Open(e.path.clone()))];
            if e.is_dir {
                items.push((self.t("Open in new tab", "باز کردن در تب جدید"), Action::NewTab(Some(e.path.clone()))));
                items.push((self.t("Pin to sidebar", "سنجاق به نوار کناری"), Action::Pin));
                items.push((self.t("Open in other pane", "باز کردن در پنل دیگر"), Action::OpenOther(e.path.clone())));
            }
            items.extend([
                (self.t("Cut", "برش"), Action::Cut),
                (self.t("Copy", "کپی"), Action::Copy),
                (self.t("Copy path", "کپی مسیر"), Action::CopyPath),
                (self.t("Rename", "تغییر نام"), Action::Rename),
                (self.t("Delete", "حذف"), Action::Delete),
                (self.t("Delete permanently", "حذف همیشگی"), Action::DeletePermanently),
                (self.t("Compress to ZIP", "فشرده‌سازی ZIP"), Action::Compress),
                (self.t("Compress to 7z", "فشرده‌سازی 7z"), Action::Compress7z),
            ]);
            items.push((self.t("Pin to Dock", "سنجاق به Dock"), Action::PinToDock));
            if crate::archive::is_rar(&e.path) {
                items.push((self.t("Extract", "استخراج"), Action::Extract));
            }
            if crate::archive::kind(&e.path).is_some() {
                items.push((self.t("Open with default app", "باز کردن با برنامه‌ی پیش‌فرض"), Action::OpenExternal));
                items.push((self.t("Extract", "استخراج"), Action::Extract));
            }
            if ops::is_picture(&e.path) {
                items.push((self.t("Rotate right (copy)", "چرخش به راست (نسخه)"), Action::Rotate(90)));
                items.push((self.t("Rotate left (copy)", "چرخش به چپ (نسخه)"), Action::Rotate(270)));
                items.push((self.t("Convert to PNG", "تبدیل به PNG"), Action::Convert("png")));
                items.push((self.t("Convert to JPG", "تبدیل به JPG"), Action::Convert("jpg")));
            }
            if two {
                items.push((self.t("Copy to other pane  F6", "کپی به پنل دیگر"), Action::OtherPane(false)));
                items.push((self.t("Move to other pane  F7", "انتقال به پنل دیگر"), Action::OtherPane(true)));
            }
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(210.0);
                for t in 0..self.set.tag_defs.len() {
                    let (rect, dot) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), if dot.hovered() { 8.0 } else { 6.0 }, self.set.tag_color(t));
                    if dot.on_hover_text(text::job(&self.set.tag_name(t), 13.0, Color32::PLACEHOLDER)).clicked() {
                        actions.push(Action::SetTag(Some(t)));
                        ui.close();
                    }
                }
                if ui.small_button("×").clicked() {
                    actions.push(Action::SetTag(None));
                    ui.close();
                }
            });
            for (label, action) in items {
                if ui.button(text::job(label, self.set.font, Color32::PLACEHOLDER)).clicked() {
                    actions.push(action);
                    ui.close();
                }
            }
        });
    }

    fn preview_panel(&mut self, ui: &mut Ui, pal: &Palette) {
        let size = self.set.font;
        let tab = self.panes[self.active].tab();
        let entry = if tab.selected.len() == 1 { tab.entries.iter().find(|e| tab.selected.contains(&e.path)) } else { None };
        let Some(e) = entry else {
            ui.label(text::job(self.t("Select one item to preview", "برای پیش‌نمایش یک مورد را انتخاب کنید"), size, pal.dim));
            return;
        };
        ui.label(text::job(&e.name, size + 2.0, pal.text));
        ui.label(text::job(&theme::date(e.modified, self.set.jalali), size - 2.0, pal.dim));
        if !e.is_dir {
            ui.label(text::job(&human_size(e.size), size - 2.0, pal.dim));
        }
        ui.add_space(8.0);
        match &self.preview {
            Some((p, Preview::Image(_, w, h), Some(texture))) if p == &e.path => {
                ui.add(egui::Image::new(texture).max_width(ui.available_width()).max_height(360.0));
                ui.label(text::job(&format!("{w} × {h}"), size - 2.0, pal.dim));
            }
            Some((p, Preview::Text(content), _)) if p == &e.path => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for line in content.lines().take(120) {
                        ui.add(egui::Label::new(text::job(line, size - 2.0, pal.text)).truncate());
                    }
                });
            }
            Some((p, Preview::Folder(dirs, files), _)) if p == &e.path => {
                let info = format!("{dirs} {} · {files} {}", self.t("folders", "پوشه"), self.t("files", "فایل"));
                ui.label(text::job(&info, size, pal.text));
            }
            _ => {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 140.0), Sense::hover());
                let (icon, color) = if e.is_dir { (Icon::Folder, pal.folder) } else { icons::for_file(&e.ext()) };
                icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(80.0, 80.0)), icon, color);
            }
        }
    }

    /// آیکون فایل: اگر بشود همان آیکون ویندوز، وگرنه آیکون خطی خودمان.
    pub fn file_icon(&mut self, ui: &Ui, rect: Rect, e: &Entry, big: bool) {
        let pal = self.set.palette();
        let ext = e.ext();
        let own = !e.is_dir && matches!(ext.as_str(), "exe" | "lnk" | "ico");
        // آیکون نوع فایل ۳۲ پیکسلی است و بزرگش تار می‌شود
        if self.set.system_icons && !self.set.outline_icons && (!big || e.is_dir || own) {
            let key = if e.is_dir { "/dir".to_owned() } else if own { e.path.to_string_lossy().into_owned() } else { format!(".{ext}") };
            if !self.sys_icons.contains_key(&key) {
                if self.icon_budget == 0 {
                    ui.ctx().request_repaint();
                } else {
                    self.icon_budget -= 1;
                    let image = if e.is_dir { win::stock_icon(3) } else if own { win::icon(&e.path) } else { win::type_icon(&ext) };
                    let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                    let texture = image.map(|i| ui.ctx().load_texture(&key, i, options));
                    if self.sys_icons.len() > 400 {
                        self.sys_icons.clear();
                    }
                    self.sys_icons.insert(key.clone(), texture);
                }
            }
            if let Some(Some(t)) = self.sys_icons.get(&key) {
                let tint = if e.hidden { Color32::from_white_alpha(128) } else { Color32::WHITE };
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(t.id(), rect, uv, tint);
                return;
            }
        }
        let (icon, color) = if e.is_dir { (Icon::Folder, pal.folder) } else { icons::for_file(&ext) };
        icons::paint(ui.painter(), rect, icon, if e.hidden { color.gamma_multiply(0.5) } else { color });
    }

    fn status_bar(&mut self, ui: &mut Ui, pal: &Palette) {
        let size = self.set.font - 1.0;
        let tab = self.panes[self.active].tab();
        let mut info = String::new();
        if tab.path.is_some() && !matches!(tab.special, Some(Special::Settings | Special::Trash)) {
            info = format!("{} {}", tab.view.len(), self.t("items", "مورد"));
            if !tab.selected.is_empty() {
                let (count, bytes) = tab.view.iter().map(|&i| &tab.entries[i]).filter(|e| tab.selected.contains(&e.path)).fold((0, 0), |a, e| (a.0 + 1, a.1 + e.size));
                info += &format!("  ·  {count} {}  {}", self.t("selected", "انتخاب"), human_size(bytes));
            }
        }
        let (loading, cancel) = (tab.loading != 0, tab.cancel.clone());
        let working = self.t("Working… show", "در حال انجام… نمایش");
        let stop = self.t("Stop", "توقف");
        ui.horizontal(|ui| {
            if loading {
                ui.spinner();
                if icon_button(ui, pal, Icon::Close, stop, false, true) {
                    cancel.store(true, Relaxed);
                }
            }
            ui.label(text::job(&info, size, pal.dim));
            if !self.jobs.is_empty() {
                ui.spinner();
                if ui.link(text::job(working, size, pal.accent)).clicked() {
                    self.tasks_open = true;
                }
            }
            if !self.status.is_empty() {
                ui.separator();
                ui.add(egui::Label::new(text::job(&self.status, size, pal.text)).truncate());
            }
        });
    }

    fn command_palette(&mut self, pal: &Palette, actions: &mut Vec<Action>) {
        let Some((mut query, mut index)) = self.palette.take() else { return };
        let all = [
            ("New folder", "پوشه‌ی جدید", Action::NewFolder),
            ("New file", "فایل جدید", Action::NewFile),
            ("New tab", "تب جدید", Action::DuplicateTab),
            ("Reopen closed tab", "باز کردن تب بسته‌شده", Action::ReopenTab),
            ("Go home", "رفتن به خانه", Action::Go(None)),
            ("Dual pane", "دو پنل", Action::Split),
            ("Toggle preview", "پیش‌نمایش", Action::TogglePreview),
            ("Toggle grid view", "نمایش کاشی", Action::ToggleGrid),
            ("Columns view", "نمای ستونی", Action::SetView(3)),
            ("Recycle Bin", "سطل بازیافت", Action::OpenTrash),
            ("Redo", "انجام دوباره", Action::Redo),
            ("Compare panes", "مقایسه‌ی پنل‌ها", Action::Compare),
            ("New window", "پنجره‌ی تازه", Action::NewWindow),
            ("Toggle sidebar", "نوار کناری", Action::ToggleSidebar),
            ("Toggle hidden files", "فایل‌های مخفی", Action::ToggleHidden),
            ("Analyze space (folder sizes)", "تحلیل فضا (حجم پوشه‌ها)", Action::Sizes),
            ("Find duplicate files", "پیدا کردن فایل‌های تکراری", Action::Duplicates),
            ("Compress to ZIP", "فشرده‌سازی ZIP", Action::Compress),
            ("Extract archive", "استخراج فایل فشرده", Action::Extract),
            ("Compress to 7z", "فشرده‌سازی 7z", Action::Compress7z),
            ("Rename (batch if many)", "تغییر نام (گروهی)", Action::Rename),
            ("Copy path", "کپی مسیر", Action::CopyPath),
            ("Pin folder", "سنجاق کردن پوشه", Action::Pin),
            ("Open terminal here", "باز کردن ترمینال", Action::Terminal),
            ("Tag red", "تگ قرمز", Action::SetTag(Some(0))),
            ("Tag green", "تگ سبز", Action::SetTag(Some(3))),
            ("Tag blue", "تگ آبی", Action::SetTag(Some(4))),
            ("Undo", "برگرداندن", Action::Undo),
            ("Start the Dock", "اجرای Dock", Action::Tool("--dock")),
            ("Task Manager", "مدیر وظیفه", Action::Tool("--tasks")),
            ("Download manager", "مدیر دانلود", Action::Tool("--downloads")),
            ("Pin to Dock", "سنجاق به Dock", Action::PinToDock),
            ("Appearance & settings", "ظاهر و تنظیمات", Action::Settings),
            ("Windows: add 'Open in FM' to folder menu", "ویندوز: افزودن FM به منوی پوشه", Action::Windows(Change::AddMenu)),
            ("Windows: restore Explorer for folders", "ویندوز: بازگرداندن Explorer", Action::Windows(Change::RestoreExplorer)),
        ];
        let ctx = self.ctx.clone();
        let (up, down, enter) = ctx.input_mut(|i| {
            (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::Enter))
        });
        let mut chosen = None;
        let modal = egui::Modal::new(egui::Id::unique("palette")).show(&ctx, |ui| {
            ui.set_width(420.0);
            let r = ui.add(egui::TextEdit::singleline(&mut query).desired_width(f32::INFINITY));
            r.request_focus();
            if r.changed() {
                index = 0;
            }
            let needle = query.to_lowercase();
            let found: Vec<_> = all.iter().filter(|c| c.0.to_lowercase().contains(&needle) || c.1.contains(&needle)).collect();
            index = if up { index.saturating_sub(1) } else if down { index + 1 } else { index }.min(found.len().saturating_sub(1));
            egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                for (n, c) in found.iter().enumerate() {
                    let r = ui.selectable_label(n == index, text::job(self.t(c.0, c.1), self.set.font, pal.text));
                    if n == index && (up || down) {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() || (enter && n == index) {
                        chosen = Some(c.2.clone());
                    }
                }
            });
        });
        if let Some(a) = chosen {
            actions.push(a);
        } else if !modal.should_close() {
            self.palette = Some((query, index));
        }
    }

    fn dialogs(&mut self, pal: &Palette, actions: &mut Vec<Action>) {
        self.command_palette(pal, actions);
        let Some(mut dialog) = self.dialog.take() else { return };
        let ctx = self.ctx.clone();
        let (mut ok, mut cancel) = (false, false);
        let mut conflict = None;
        let size = self.set.font;
        let modal = egui::Modal::new(egui::Id::unique("dialog")).show(&ctx, |ui| {
            ui.set_width(400.0);
            let label = |ui: &mut Ui, s: &str| ui.label(text::job(s, size, pal.text));
            match &mut dialog {
                Dialog::Delete(paths, permanent) => {
                    let question = if *permanent {
                        self.t("item(s): delete permanently? This cannot be undone.", "مورد برای همیشه حذف شود؟ برگشت ندارد.")
                    } else {
                        self.t("item(s) → Recycle Bin?", "مورد به سطل بازیافت برود؟")
                    };
                    label(ui, &format!("{} {question}", paths.len()));
                    // Enter فقط حذف به سطل را تأیید می‌کند، نه حذف همیشگی را
                    ok |= !*permanent && ui.input(|s| s.key_pressed(Key::Enter));
                    for p in paths.iter().take(6) {
                        ui.label(text::job(&p.file_name().unwrap_or_default().to_string_lossy(), size - 1.0, pal.dim));
                    }
                }
                Dialog::Conflict { names, .. } => {
                    label(ui, &format!("{} {}", names.len(), self.t("item(s) already exist here:", "مورد از قبل این‌جا هست:")));
                    for name in names.iter().take(6) {
                        ui.label(text::job(name, size - 1.0, pal.dim));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for (n, name) in [self.t("Keep both", "هر دو بمانند"), self.t("Replace", "جایگزین کن"), self.t("Skip", "رد شو")].into_iter().enumerate() {
                            if ui.button(text::job(name, size, pal.text)).clicked() {
                                conflict = Some(n);
                            }
                        }
                    });
                    ui.label(text::job(self.t("Replaced items go to the Recycle Bin.", "مورد جایگزین‌شده به سطل بازیافت می‌رود."), size - 2.0, pal.dim));
                }
                Dialog::Tag { name, color, .. } => {
                    label(ui, self.t("Tag name and colour", "نام و رنگ تگ"));
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if !r.lost_focus() && name.is_empty() {
                        r.request_focus();
                    }
                    ui.color_edit_button_srgba(color);
                }
                Dialog::PinName(path, name) => {
                    label(ui, self.t("Name in the sidebar (empty: real name)", "نام در نوار کناری (خالی: نام اصلی)"));
                    ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    ui.label(text::job(&path.display().to_string(), size - 2.0, pal.dim));
                }
                Dialog::Purge(items) => {
                    let text = if items.is_empty() {
                        self.t("Empty the Recycle Bin? This cannot be undone.", "سطل بازیافت خالی شود؟ برگشت ندارد.")
                    } else {
                        self.t("Delete the selected items forever?", "موارد انتخاب‌شده برای همیشه حذف شوند؟")
                    };
                    label(ui, text);
                }
                Dialog::Name(kind, name) => {
                    let title = match kind {
                        NameKind::Folder => self.t("New folder", "پوشه‌ی جدید"),
                        NameKind::File => self.t("New file", "فایل جدید"),
                        NameKind::Rename(_) => self.t("Rename", "تغییر نام"),
                    };
                    label(ui, title);
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    ok |= r.lost_focus() && ui.input(|s| s.key_pressed(Key::Enter));
                    if !r.lost_focus() {
                        r.request_focus();
                    }
                    ui.label(text::job(name, size - 1.0, pal.dim));
                }
                Dialog::Batch { paths, pattern, find, replace } => {
                    label(ui, self.t("Batch rename  ({name} = old name, {n} = number)", "تغییر نام گروهی  ({name} نام قبلی، {n} شماره)"));
                    egui::Grid::new("batch").num_columns(2).show(ui, |ui| {
                        for (title, value) in [(self.t("Pattern", "الگو"), &mut *pattern), (self.t("Find", "پیدا کن"), &mut *find), (self.t("Replace", "جایگزین"), &mut *replace)] {
                            label(ui, title);
                            ui.add(egui::TextEdit::singleline(value).desired_width(280.0));
                            ui.end_row();
                        }
                    });
                    for name in fs_ops::batch_names(paths, pattern, find, replace).iter().take(8) {
                        ui.label(text::job(name, size - 1.0, pal.dim));
                    }
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !matches!(dialog, Dialog::Conflict { .. }) {
                    ok |= ui.button(text::job(self.t("OK", "تأیید"), size, pal.text)).clicked();
                }
                cancel |= ui.button(text::job(self.t("Cancel", "انصراف"), size, pal.text)).clicked();
            });
        });
        if let Some(choice) = conflict {
            if let Dialog::Conflict { mut paths, dir, cut, names } = dialog {
                if choice == 2 {
                    paths.retain(|p| !p.file_name().is_some_and(|n| names.iter().any(|x| n.to_string_lossy() == *x)));
                }
                if !paths.is_empty() {
                    self.do_transfer(paths, dir, cut, choice == 1);
                }
            }
            return;
        }
        if !ok {
            if !cancel && !modal.should_close() {
                self.dialog = Some(dialog);
            }
            return;
        }
        match dialog {
            Dialog::Delete(paths, permanent) => self.delete(paths, permanent),
            Dialog::Conflict { .. } => {}
            Dialog::Tag { index, name, color } => {
                let name = name.replace(['|', '\n', '\r'], " ").trim().to_string();
                if name.is_empty() {
                    return;
                }
                match index.filter(|&n| n < self.set.tag_defs.len()) {
                    // نام پیش‌فرضِ دست‌نخورده قابل ترجمه می‌ماند
                    Some(n) if name == self.set.tag_name(n) => self.set.tag_defs[n].0 = color,
                    Some(n) => self.set.tag_defs[n] = (color, name),
                    None => self.set.tag_defs.push((color, name)),
                }
            }
            Dialog::PinName(path, name) => {
                self.set.pin_names.retain(|p| p.0 != path);
                let name = name.replace(['|', '\n', '\r'], " ").trim().to_string();
                if !name.is_empty() {
                    self.set.pin_names.push((path, name));
                }
            }
            Dialog::Purge(items) => self.purge_trash(items),
            Dialog::Name(kind, name) => {
                if !fs_ops::valid_name(&name) {
                    self.status = self.t("Invalid name", "نام نامعتبر است").into();
                    return;
                }
                let dir = self.here();
                let title = self.t("Working", "در حال انجام");
                self.run_job(title, vec![], move |_| match (kind, dir) {
                    (NameKind::Rename(old), _) => match fs_ops::rename(&old, &name) {
                        Ok(new) => (Ok(()), Some(Undo::Moved(vec![(new, old)]))),
                        Err(e) => (Err(e.to_string()), None),
                    },
                    (kind, Some(dir)) => {
                        let target = dir.join(name.trim());
                        let made = match kind {
                            NameKind::Folder => std::fs::create_dir(&target),
                            _ => std::fs::File::create_new(&target).map(drop),
                        };
                        match made {
                            Ok(()) => (Ok(()), Some(Undo::Created(vec![target]))),
                            Err(e) => (Err(e.to_string()), None),
                        }
                    }
                    _ => (Ok(()), None),
                });
            }
            Dialog::Batch { paths, pattern, find, replace } => {
                let names = fs_ops::batch_names(&paths, &pattern, &find, &replace);
                let title = self.t("Renaming", "در حال تغییر نام");
                self.run_job(title, vec![], move |_| {
                    let (mut done, mut errors) = (vec![], vec![]);
                    for (old, name) in paths.iter().zip(names) {
                        if old.file_name().is_some_and(|n| n.to_string_lossy() == name) {
                            continue;
                        }
                        match fs_ops::rename(old, &name) {
                            Ok(new) => done.push((new, old.clone())),
                            Err(e) => errors.push(e.to_string()),
                        }
                    }
                    let undo = (!done.is_empty()).then_some(Undo::Moved(done));
                    (if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) }, undo)
                });
            }
        }
    }
}

pub fn usage_bar(p: &Painter, pal: &Palette, rect: Rect, free: u64, total: u64) {
    let used = 1.0 - free as f32 / total.max(1) as f32;
    p.rect_filled(rect, 3.0, pal.line);
    let color = if used > 0.9 { Color32::from_rgb(239, 68, 68) } else { pal.accent };
    p.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width() * used.clamp(0.0, 1.0), rect.height())), 3.0, color);
}
