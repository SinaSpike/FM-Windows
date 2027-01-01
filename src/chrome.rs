//! قاب برنامه: نوار تب بالای پنجره، نوار آدرس، نوار کناری و دکمه‌های پنجره.
use crate::{
    Action, App, Special,
    icons::{self, Icon},
    text,
    theme::Palette,
    ui::{icon_button, usage_bar, write},
};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Key, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    ViewportCommand, pos2, vec2, viewport::ResizeDirection,
};
use std::path::{Path, PathBuf};

/// گزینه‌ی منو؛ `true` یعنی کلیک شد و منو بسته می‌شود.
pub fn menu_item(ui: &mut Ui, label: &str, on: bool, size: f32) -> bool {
    let clicked = ui.add(egui::Button::selectable(on, text::job(label, size, Color32::PLACEHOLDER)).min_size(vec2(190.0, 26.0))).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn is_network(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.starts_with(r"\\") && !s.starts_with(r"\\wsl")
}

impl App {
    pub fn tab_title(&self, pane: usize, n: usize) -> (Icon, String) {
        let tab = &self.panes[pane].tabs[n];
        match (&tab.special, &tab.path) {
            (Some(Special::Settings), _) => (Icon::Settings, self.t("Settings", "تنظیمات").into()),
            (Some(Special::Trash), _) => (Icon::Trash, self.t("Recycle Bin", "سطل بازیافت").into()),
            (Some(Special::Search(q)), _) => (Icon::Search, q.clone()),
            (_, None) => (Icon::Home, self.t("Home", "خانه").into()),
            (_, Some(p)) => (Icon::Folder, self.pin_name(p)),
        }
    }

    /// تب‌های یک پنل؛ `drag` یعنی می‌شود جابه‌جا یا به پنل دوم کشید.
    pub fn tab_strip(&mut self, ui: &mut Ui, pal: &Palette, pane: usize, height: f32, actions: &mut Vec<Action>) {
        let count = self.panes[pane].tabs.len();
        let width = ((ui.available_width() - 150.0) / count as f32 - 4.0).clamp(60.0, 240.0);
        let mut rects = vec![];
        for n in 0..count {
            let on = n == self.panes[pane].current;
            let (icon, title) = self.tab_title(pane, n);
            let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
            rects.push(rect);
            let radius = CornerRadius::same(self.set.radius as u8);
            if on {
                ui.painter().rect_filled(rect, radius, pal.hover);
                ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, pal.line), StrokeKind::Inside);
            } else if r.hovered() {
                ui.painter().rect_filled(rect, radius, pal.card);
            } else if n > 0 && n != self.panes[pane].current + 1 {
                ui.painter().vline(rect.left() - 2.0, rect.y_range().shrink(9.0), Stroke::new(1.0, pal.line));
            }
            let color = if icon == Icon::Folder { pal.folder } else { pal.dim };
            icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(15.0, 15.0)), icon, color);
            write(ui.painter(), pos2(rect.left() + 34.0, rect.center().y), &title, self.set.font, if on { pal.text } else { pal.dim }, width - 62.0);
            let close = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
            let over = r.hover_pos().is_some_and(|p| close.contains(p));
            if count > 1 && (on || r.hovered()) {
                if over {
                    ui.painter().rect_filled(close, 4.0, pal.line);
                }
                icons::paint(ui.painter(), close.shrink(5.0), Icon::Close, pal.text);
            }
            if r.middle_clicked() || (r.clicked() && over && count > 1) {
                self.active = pane;
                actions.push(Action::CloseTab(n));
            } else if r.clicked() {
                self.active = pane;
                actions.push(Action::SelectTab(n));
            }
            if r.drag_started_by(egui::PointerButton::Primary) && pane == 0 {
                self.active = 0;
                self.dragged_tab = Some(n);
            }
            r.context_menu(|ui| {
                self.active = pane;
                let size = self.set.font;
                if menu_item(ui, self.t("Duplicate tab", "تکرار تب"), false, size) {
                    actions.push(Action::SelectTab(n));
                    actions.push(Action::DuplicateTab);
                }
                if pane == 0 && self.panes.len() == 1 && count > 1 && menu_item(ui, self.t("Move to second pane", "بردن به پنل دوم"), false, size) {
                    actions.push(Action::SplitTab(n));
                }
                if count > 1 && menu_item(ui, self.t("Close tab", "بستن تب"), false, size) {
                    actions.push(Action::CloseTab(n));
                }
                if menu_item(ui, self.t("Reopen closed tab", "باز کردن تب بسته‌شده"), false, size) {
                    actions.push(Action::ReopenTab);
                }
            });
        }
        let (plus, r) = ui.allocate_exact_size(vec2(28.0, height), Sense::click());
        ui.painter().circle_filled(plus.center(), 13.0, if r.hovered() { pal.hover } else { pal.card });
        icons::paint(ui.painter(), Rect::from_center_size(plus.center(), vec2(15.0, 15.0)), Icon::Plus, pal.text);
        if r.on_hover_text("Ctrl+T").clicked() {
            self.active = pane;
            actions.push(Action::NewTab(None));
        }
        // رها کردن تب کشیده‌شده
        let Some(from) = self.dragged_tab.filter(|_| pane == 0) else { return };
        let (pos, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if down {
            return;
        }
        self.dragged_tab = None;
        let Some(p) = pos else { return };
        if let Some(to) = rects.iter().position(|r| r.contains(p)) {
            actions.push(Action::MoveTab(from, to));
        } else {
            let screen = ui.ctx().content_rect();
            if p.y > screen.top() + 110.0 && p.x > screen.left() + screen.width() * 0.65 {
                actions.push(Action::SplitTab(from));
            }
        }
    }

    pub fn title_bar(&mut self, ui: &mut Ui, pal: &Palette, actions: &mut Vec<Action>) {
        let full = ui.available_width();
        let custom = self.set.titlebar;
        let height = 34.0;
        // فضای خالی نوار: جابه‌جایی و بزرگ کردن پنجره
        let area = Rect::from_min_size(ui.cursor().min, vec2(full, height));
        let background = ui.interact(area, ui.scope_id().with("caption"), Sense::click_and_drag());
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        if custom {
            if background.double_clicked() {
                ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            } else if background.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }
        ui.horizontal(|ui| {
            ui.set_height(height);
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button(ui, pal, Icon::Sidebar, "Ctrl+B", false, true) {
                actions.push(Action::ToggleSidebar);
            }
            ui.add_space(10.0);
            let room = ui.available_width() - if custom { 140.0 } else { 0.0 };
            ui.allocate_ui_with_layout(vec2(room, height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                self.tab_strip(ui, pal, 0, height, actions);
            });
            if !custom {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (n, icon) in [Icon::Close, if maximized { Icon::Restore } else { Icon::Maximize }, Icon::Minimize].into_iter().enumerate() {
                    let (rect, r) = ui.allocate_exact_size(vec2(44.0, height), Sense::click());
                    if r.hovered() {
                        ui.painter().rect_filled(rect, 4.0, if n == 0 { Color32::from_rgb(196, 43, 28) } else { pal.hover });
                    }
                    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(13.0, 13.0)), icon, if n == 0 && r.hovered() { Color32::WHITE } else { pal.text });
                    if r.clicked() {
                        ui.ctx().send_viewport_cmd(match n {
                            0 => ViewportCommand::Close,
                            1 => ViewportCommand::Maximized(!maximized),
                            _ => ViewportCommand::Minimized(true),
                        });
                    }
                }
            });
        });
    }

    /// لبه‌های پنجره‌ی بدون قاب برای تغییر اندازه
    pub fn resize_edges(&self, ctx: &egui::Context) {
        if !self.set.titlebar || ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let screen = ctx.content_rect();
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let (w, n) = (p.x - screen.left() < 5.0, p.y - screen.top() < 4.0);
        let (e, s) = (screen.right() - p.x < 5.0, screen.bottom() - p.y < 5.0);
        let (direction, cursor) = match (n, s, w, e) {
            (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNwSe),
            (true, _, _, true) => (ResizeDirection::NorthEast, CursorIcon::ResizeNeSw),
            (_, true, true, _) => (ResizeDirection::SouthWest, CursorIcon::ResizeNeSw),
            (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeNwSe),
            (true, ..) => (ResizeDirection::North, CursorIcon::ResizeVertical),
            (_, true, ..) => (ResizeDirection::South, CursorIcon::ResizeVertical),
            (_, _, true, _) => (ResizeDirection::West, CursorIcon::ResizeHorizontal),
            (.., true) => (ResizeDirection::East, CursorIcon::ResizeHorizontal),
            _ => return,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }

    pub fn nav_bar(&mut self, ui: &mut Ui, pal: &Palette, actions: &mut Vec<Action>) {
        let i = self.active.min(self.panes.len() - 1);
        ui.horizontal(|ui| {
            ui.set_height(38.0);
            ui.spacing_mut().item_spacing.x = 10.0;
            let tab = self.panes[i].tab();
            let (back, forward, up) = (!tab.back.is_empty(), !tab.forward.is_empty(), tab.path.is_some());
            for (icon, hint, enabled, action) in [
                (Icon::Back, "Alt+←", back, Action::Back),
                (Icon::Forward, "Alt+→", forward, Action::Forward),
                (Icon::Up, "Alt+↑", up, Action::Up),
                (Icon::Refresh, "F5", true, Action::Refresh),
            ] {
                if icon_button(ui, pal, icon, hint, false, enabled) {
                    actions.push(action);
                }
            }
            let search_w = if self.search_open { (ui.available_width() * 0.3).clamp(150.0, 320.0) } else { 0.0 };
            let width = (ui.available_width() - 48.0 - if search_w > 0.0 { search_w + 10.0 } else { 0.0 }).max(120.0);
            let (bar, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
            let radius = CornerRadius::same((self.set.radius * 2.0).min(18.0) as u8);
            ui.painter().rect_filled(bar, radius, pal.bg);
            ui.painter().rect_stroke(bar, radius, Stroke::new(1.0, pal.line.gamma_multiply(0.6)), StrokeKind::Inside);
            let buttons = Rect::from_min_max(pos2(bar.right() - 76.0, bar.top() + 3.0), pos2(bar.right() - 6.0, bar.bottom() - 3.0));
            let path_area = Rect::from_min_max(pos2(bar.left() + 8.0, bar.top() + 3.0), pos2(buttons.left() - 6.0, bar.bottom() - 3.0));
            ui.scope_builder(UiBuilder::new().id_salt("address").max_rect(path_area).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.set_clip_rect(path_area);
                self.breadcrumbs(ui, pal, i, actions);
            });
            ui.scope_builder(UiBuilder::new().id_salt("address-buttons").max_rect(buttons).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, pal, Icon::Search, self.t("Search  Ctrl+F", "جست‌وجو  Ctrl+F"), self.search_open, true) {
                    self.search_open = !self.search_open;
                    self.focus_filter = self.search_open;
                    if !self.search_open {
                        let tab = self.panes[i].tab_mut();
                        tab.filter.clear();
                        tab.dirty = true;
                        tab.search_at = Some(0.0);
                    }
                }
                if icon_button(ui, pal, Icon::Terminal, self.t("Open terminal here", "باز کردن ترمینال"), false, up) {
                    actions.push(Action::Terminal);
                }
            });
            if self.search_open {
                let hint = self.t("Search · ext:pdf", "جست‌وجو · ext:pdf");
                let size = self.set.font;
                let focus = std::mem::take(&mut self.focus_filter);
                let live = self.set.live_search;
                let now = ui.input(|s| s.time);
                let tab = self.panes[i].tab_mut();
                let r = ui.add_sized(
                    [search_w, 36.0],
                    egui::TextEdit::singleline(&mut tab.filter).hint_text(text::job(hint, size, pal.dim)).align(egui::Align2::LEFT_CENTER),
                );
                if focus {
                    r.request_focus();
                }
                if r.changed() {
                    tab.dirty = true;
                    if live {
                        tab.search_at = Some(now + 0.35);
                    }
                }
                if r.lost_focus() && ui.input(|s| s.key_pressed(Key::Enter)) && !tab.filter.trim().is_empty() {
                    actions.push(Action::Search);
                }
                if r.lost_focus() && ui.input(|s| s.key_pressed(Key::Escape)) {
                    tab.filter.clear();
                    tab.dirty = true;
                    tab.search_at = Some(0.0);
                    self.search_open = false;
                }
            }
            let busy = !self.jobs.is_empty();
            let at = ui.cursor().min;
            if icon_button(ui, pal, Icon::Tasks, self.t("Operations", "کارها"), self.tasks_open, true) {
                self.tasks_open = !self.tasks_open;
            }
            if busy || !self.status.is_empty() {
                ui.painter().circle_filled(at + vec2(27.0, 5.0), 3.5, pal.accent);
            }
        });
    }

    /// پنجره‌ی کوچک کارهای در حال انجام
    pub fn operations(&mut self, ctx: &egui::Context, pal: &Palette) {
        if !self.tasks_open {
            return;
        }
        let size = self.set.font;
        egui::Area::new(egui::Id::unique("operations")).order(egui::Order::Foreground).anchor(egui::Align2::RIGHT_TOP, vec2(-8.0, 92.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
                ui.set_width(330.0);
                ui.label(text::job(self.t("Operations", "کارها"), size + 2.0, pal.text));
                if self.jobs.is_empty() {
                    let message = if self.status.is_empty() { self.t("Nothing running", "کاری در حال انجام نیست").to_string() } else { self.status.clone() };
                    ui.add(egui::Label::new(text::job(&message, size, pal.dim)).wrap());
                }
                for job in &self.jobs {
                    use std::sync::atomic::Ordering::Relaxed;
                    let (done, total) = (job.done.load(Relaxed), job.total.load(Relaxed));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(text::job(&job.title, size, pal.text));
                        ui.label(text::job(&crate::theme::human_size(done), size - 2.0, pal.dim));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, pal, Icon::Close, self.t("Cancel", "لغو"), false, true) {
                                job.cancel.store(true, Relaxed);
                            }
                            let paused = job.paused.load(Relaxed);
                            if icon_button(ui, pal, if paused { Icon::Play } else { Icon::Pause }, self.t("Pause / resume", "توقف / ادامه"), paused, true) {
                                job.paused.store(!paused, Relaxed);
                            }
                        });
                    });
                    if total > 0 {
                        ui.add(egui::ProgressBar::new((done as f32 / total as f32).min(1.0)).show_percentage().fill(pal.accent));
                    } else {
                        ui.spinner();
                    }
                }
            });
        });
    }

    fn side_item(&self, ui: &mut Ui, pal: &Palette, icon: Icon, color: Color32, label: &str, on: bool) -> Response {
        let height = self.set.row + 2.0;
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let radius = CornerRadius::same(self.set.radius as u8);
        if on || r.hovered() {
            ui.painter().rect_filled(rect, radius, if on { pal.hover } else { pal.card });
        }
        if on {
            ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 8.0), vec2(3.0, height - 16.0)), 2.0, pal.accent);
        }
        let side = (self.set.icon - 1.0).min(height - 6.0);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(side, side)), icon, color);
        write(ui.painter(), pos2(rect.left() + 40.0, rect.center().y), label, self.set.font, pal.text, rect.width() - 46.0);
        r
    }

    /// عنوان بخش؛ با کلیک جمع می‌شود. `true` یعنی باز است.
    fn section(&mut self, ui: &mut Ui, pal: &Palette, bit: u32, label: &str) -> bool {
        ui.add_space(8.0);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        let folded = (self.set.folded as u32) & bit != 0;
        let color = if r.hovered() { pal.text } else { pal.dim };
        write(ui.painter(), pos2(rect.left() + 10.0, rect.center().y), label, self.set.font - 2.0, color, rect.width() - 40.0);
        if folded || r.hovered() {
            icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(12.0, 12.0)), if folded { Icon::ChevronRight } else { Icon::ChevronDown }, color);
        }
        if r.clicked() {
            self.set.folded = ((self.set.folded as u32) ^ bit) as f32;
        }
        !folded
    }

    /// مورد پوشه در نوار کناری؛ مقصد رها کردن فایل هم هست.
    fn side_folder(&mut self, ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, path: &PathBuf, removable: bool, actions: &mut Vec<Action>) {
        let tab = self.panes[self.active].tab();
        let on = tab.special.is_none() && tab.path.as_ref() == Some(path);
        let r = self.side_item(ui, pal, icon, pal.accent, label, on);
        self.drop_targets.push((r.rect, path.clone()));
        if r.clicked() {
            actions.push(Action::Go(Some(path.clone())));
        }
        if r.middle_clicked() {
            actions.push(Action::NewTab(Some(path.clone())));
        }
        r.context_menu(|ui| {
            let size = self.set.font;
            if menu_item(ui, self.t("Open in new tab", "باز کردن در تب جدید"), false, size) {
                actions.push(Action::NewTab(Some(path.clone())));
            }
            if menu_item(ui, self.t("Open in other pane", "باز کردن در پنل دیگر"), false, size) {
                actions.push(Action::OpenOther(path.clone()));
            }
            if menu_item(ui, self.t("Rename in sidebar", "تغییر نام در نوار کناری"), false, size) {
                actions.push(Action::RenamePin(path.clone()));
            }
            if removable && menu_item(ui, self.t("Unpin", "برداشتن سنجاق"), false, size) {
                actions.push(Action::Unpin(path.clone()));
            }
        });
    }

    fn place_label(&self, en: &'static str, fa: &'static str, path: &Path) -> String {
        match self.set.pin_names.iter().find(|p| p.0 == path) {
            Some((_, name)) => name.clone(),
            None => self.t(en, fa).into(),
        }
    }

    /// چند واحد از پایین پنجره پشت Dock است (هر ثانیه یک بار اندازه گرفته می‌شود)
    fn dock_overlap(&mut self) -> f32 {
        let now = self.ctx.input(|i| i.time);
        if now - self.overlap.0 > 1.0 {
            let top = crate::shared::config_file("dock.top")
                .and_then(|f| std::fs::read_to_string(f).ok())
                .and_then(|s| s.trim().parse::<i32>().ok())
                .filter(|&y| y > 0 && crate::win::is_open(crate::dock::TITLE));
            let pixels = crate::win::hidden_below("FM", top);
            self.overlap = (now, (pixels / self.ctx.pixels_per_point()).min(110.0));
        }
        self.overlap.1
    }

    pub fn sidebar(&mut self, ui: &mut Ui, pal: &Palette, actions: &mut Vec<Action>) {
        // پایین: همیشه دیده می‌شود
        // کمی بالاتر از لبه، و اگر Dock روی پنجره افتاده باز هم بالاتر
        let lift = 10 + self.dock_overlap().round() as i32;
        let frame = egui::Frame::new().inner_margin(egui::Margin { bottom: lift.min(127) as i8, ..Default::default() });
        egui::Panel::bottom("side_bottom").frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let on = self.panes[self.active].tab().special == Some(Special::Settings);
            if self.side_item(ui, pal, Icon::Settings, pal.text, self.t("Settings", "تنظیمات"), on).clicked() {
                actions.push(Action::OpenSettings);
            }
        });
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let home = {
                let tab = self.panes[self.active].tab();
                tab.path.is_none() && tab.special.is_none()
            };
            if self.side_item(ui, pal, Icon::Home, pal.accent, self.t("Home", "خانه"), home).clicked() {
                actions.push(Action::Go(None));
            }
            if self.section(ui, pal, 1, self.t("Pinned", "سنجاق‌شده")) {
                for (icon, en, fa, path) in self.places.clone() {
                    let label = self.place_label(en, fa, &path);
                    self.side_folder(ui, pal, icon, &label, &path, false, actions);
                }
                for path in self.set.pinned.clone() {
                    if !is_network(&path) {
                        let label = self.pin_name(&path);
                        self.side_folder(ui, pal, Icon::Folder, &label, &path, true, actions);
                    }
                }
            }
            if self.section(ui, pal, 2, self.t("Tags", "تگ‌ها")) {
                for n in 0..self.set.tag_defs.len() {
                    let label = self.set.tag_name(n);
                    let on = self.panes[self.active].tab().special == Some(Special::Tag(n));
                    let r = self.side_item(ui, pal, Icon::Tag, self.set.tag_color(n), &label, on);
                    if r.clicked() {
                        actions.push(Action::ShowTag(n));
                    }
                    r.context_menu(|ui| {
                        let size = self.set.font;
                        if menu_item(ui, self.t("Edit tag", "ویرایش تگ"), false, size) {
                            actions.push(Action::EditTag(Some(n)));
                        }
                        if menu_item(ui, self.t("Delete tag", "حذف تگ"), false, size) {
                            actions.push(Action::RemoveTag(n));
                        }
                    });
                }
                if self.side_item(ui, pal, Icon::Plus, pal.dim, self.t("New tag", "تگ تازه"), false).clicked() {
                    actions.push(Action::EditTag(None));
                }
            }
            if self.section(ui, pal, 4, self.t("Drives", "درایوها")) {
                for (path, space) in self.drives.clone() {
                    let name = path.display().to_string();
                    let label = match name.strip_suffix('\\') {
                        Some(letter) => format!("{} ({letter})", self.t("Local Disk", "درایو")),
                        None => name,
                    };
                    let label = self.set.pin_names.iter().find(|p| p.0 == path).map_or(label, |p| p.1.clone());
                    let tab = self.panes[self.active].tab();
                    let on = tab.special.is_none() && tab.path.as_ref() == Some(&path);
                    let r = self.side_item(ui, pal, Icon::Drive, pal.text, &label, on);
                    if let Some((free, total)) = space {
                        let bar = Rect::from_min_size(pos2(r.rect.left() + 40.0, r.rect.bottom() - 4.0), vec2(r.rect.width() - 50.0, 2.0));
                        usage_bar(ui.painter(), pal, bar, free, total);
                    }
                    self.drop_targets.push((r.rect, path.clone()));
                    if r.clicked() {
                        actions.push(Action::Go(Some(path.clone())));
                    }
                    if r.middle_clicked() {
                        actions.push(Action::NewTab(Some(path)));
                    }
                }
            }
            if !self.cloud.is_empty() && self.section(ui, pal, 8, self.t("Cloud and Linux", "ابر و لینوکس")) {
                for (linux, name, path) in self.cloud.clone() {
                    self.side_folder(ui, pal, if linux { Icon::Terminal } else { Icon::Cloud }, &name, &path, false, actions);
                }
            }
            if self.section(ui, pal, 16, self.t("Network", "شبکه")) {
                for path in self.set.pinned.clone() {
                    if is_network(&path) {
                        let label = self.pin_name(&path);
                        self.side_folder(ui, pal, Icon::Network, &label, &path, true, actions);
                    }
                }
                let r = self.side_item(ui, pal, Icon::Network, pal.accent, self.t("Open network path…", "باز کردن مسیر شبکه…"), false);
                if r.clicked() {
                    self.panes[self.active].address = Some(r"\\".into());
                }
            }
            ui.add_space(8.0);
            let on = self.panes[self.active].tab().special == Some(Special::Trash);
            if self.side_item(ui, pal, Icon::Trash, pal.text, self.t("Recycle Bin", "سطل بازیافت"), on).clicked() {
                actions.push(Action::OpenTrash);
            }
            if self.side_item(ui, pal, Icon::Download, pal.text, self.t("Downloader", "دانلودر"), false).clicked() {
                actions.push(Action::Tool("--downloads"));
            }
            if self.side_item(ui, pal, Icon::Wrench, pal.text, self.t("Cleaner", "پاک‌سازی"), false).clicked() {
                actions.push(Action::Tool("--clean"));
            }
        });
    }
}
