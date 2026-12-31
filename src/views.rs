//! نماهای ویژه: سطل بازیافت، نمای ستونی و نقشه‌ی حجم.
use crate::{
    Action, App, Dialog,
    fs_ops::Entry,
    icons::{self, Icon},
    text,
    theme::{self, Palette, human_size},
    ui::write,
};
use eframe::egui::{self, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::PathBuf;

/// مستطیل را به نسبت وزن‌ها تقسیم می‌کند (وزن‌ها از بزرگ به کوچک).
pub fn split_map(rect: Rect, weights: &[f64], out: &mut Vec<Rect>) {
    if weights.len() <= 1 {
        out.extend(weights.first().map(|_| rect));
        return;
    }
    let total: f64 = weights.iter().sum();
    let (mut sum, mut cut) = (0.0, 0);
    while cut < weights.len() - 1 && sum + weights[cut] / 2.0 < total / 2.0 {
        sum += weights[cut];
        cut += 1;
    }
    if cut == 0 {
        (cut, sum) = (1, weights[0]);
    }
    let share = (sum / total.max(1.0)) as f32;
    let (a, b) = if rect.width() >= rect.height() {
        rect.split_left_right_at_fraction(share)
    } else {
        rect.split_top_bottom_at_fraction(share)
    };
    split_map(a, &weights[..cut], out);
    split_map(b, &weights[cut..], out);
}

impl App {
    pub fn treemap(&mut self, ui: &mut Ui, pal: &Palette, i: usize, actions: &mut Vec<Action>) {
        let tab = self.panes[i].tab();
        let items: Vec<Entry> = tab.view.iter().map(|&n| &tab.entries[n]).filter(|e| e.size > 0).take(40).cloned().collect();
        if items.is_empty() {
            return;
        }
        let height = (ui.available_height() * 0.45).min(320.0);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let mut rects = vec![];
        split_map(area, &items.iter().map(|e| e.size as f64).collect::<Vec<_>>(), &mut rects);
        for (n, (e, rect)) in items.iter().zip(rects).enumerate() {
            let rect = rect.shrink(1.5);
            let r = ui.interact(rect, ui.scope_id().with(("map", n)), Sense::click());
            let base = if e.is_dir { pal.accent } else { icons::for_file(&e.ext()).1 };
            ui.painter().rect_filled(rect, 4.0, base.gamma_multiply(if r.hovered() { 0.55 } else { 0.32 }));
            if rect.width() > 60.0 && rect.height() > 34.0 {
                write(ui.painter(), pos2(rect.left() + 7.0, rect.top() + 12.0), &e.name, self.set.font - 2.0, pal.text, rect.width() - 12.0);
                write(ui.painter(), pos2(rect.left() + 7.0, rect.top() + 27.0), &human_size(e.size), self.set.font - 3.0, pal.dim, rect.width() - 12.0);
            }
            if r.clicked() {
                self.panes[i].tab_mut().selected = [e.path.clone()].into();
            }
            if r.double_clicked() && e.is_dir {
                actions.push(Action::Go(Some(e.path.clone())));
            }
            r.on_hover_text(text::job(&format!("{}  {}", e.name, human_size(e.size)), 13.0, Color32::PLACEHOLDER));
        }
        ui.add_space(8.0);
    }

    /// نمای ستونی: پوشه‌های بالاتر کنار پوشه‌ی فعلی
    pub fn column_view(&mut self, ui: &mut Ui, pal: &Palette, i: usize, actions: &mut Vec<Action>) {
        let Some(path) = self.panes[i].tab().path.clone() else { return };
        let width = (ui.available_width() / 3.0).clamp(180.0, 300.0);
        let parents = (((ui.available_width() / width) as usize).saturating_sub(2)).clamp(1, 3);
        let mut chain: Vec<PathBuf> = path.ancestors().skip(1).take(parents).map(PathBuf::from).collect();
        chain.reverse();
        let selected = self.panes[i].tab().selected.clone();
        let child = if selected.len() == 1 { selected.first().filter(|p| p.is_dir()).cloned() } else { None };
        let area = ui.available_rect_before_wrap();
        let mut x = area.left();
        // ستون‌های بالاتر، پوشه‌ی فعلی، و محتوای پوشه‌ی انتخاب‌شده
        let columns: Vec<(PathBuf, Option<PathBuf>, bool)> = chain
            .iter()
            .enumerate()
            .map(|(n, dir)| (dir.clone(), Some(chain.get(n + 1).cloned().unwrap_or_else(|| path.clone())), false))
            .chain([(path.clone(), None, true)])
            .chain(child.map(|c| (c, None, false)))
            .collect();
        let hidden = self.set.hidden;
        for (n, (dir, marked, current)) in columns.into_iter().enumerate() {
            let entries: Vec<Entry> = if current {
                let tab = self.panes[i].tab();
                tab.view.iter().map(|&x| tab.entries[x].clone()).collect()
            } else {
                self.column(&dir).map(|l| l.iter().filter(|e| hidden || !e.hidden).cloned().collect()).unwrap_or_default()
            };
            let rect = Rect::from_min_max(pos2(x, area.top()), pos2((x + width).min(area.right()), area.bottom()));
            if rect.width() < 60.0 {
                break;
            }
            x += width + 8.0;
            ui.scope_builder(egui::UiBuilder::new().id_salt(("column", n)).max_rect(rect), |ui| {
                ui.set_clip_rect(rect);
                ui.spacing_mut().item_spacing.y = 0.0;
                let row = self.set.row + 2.0;
                egui::ScrollArea::vertical().id_salt(("column-scroll", &dir)).auto_shrink(false).show_rows(ui, row, entries.len(), |ui, range| {
                    for k in range {
                        let e = &entries[k];
                        let (line, r) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                        let on = if current { selected.contains(&e.path) } else { marked.as_ref() == Some(&e.path) };
                        if on || r.hovered() {
                            ui.painter().rect_filled(line, CornerRadius::same(self.set.radius as u8), if on { pal.accent.gamma_multiply(0.2) } else { pal.hover });
                        }
                        self.file_icon(ui, Rect::from_center_size(pos2(line.left() + 14.0, line.center().y), vec2(17.0, 17.0)), e, false);
                        write(ui.painter(), pos2(line.left() + 30.0, line.center().y), &e.name, self.set.font, pal.text, line.width() - 46.0);
                        if e.is_dir {
                            icons::paint(ui.painter(), Rect::from_center_size(pos2(line.right() - 9.0, line.center().y), vec2(9.0, 9.0)), Icon::ChevronRight, pal.dim);
                        }
                        if current {
                            self.row_events(&r, i, k, e, ui.input(|s| s.modifiers), actions);
                        } else if r.clicked() {
                            actions.push(if e.is_dir { Action::Go(Some(e.path.clone())) } else { Action::Open(e.path.clone()) });
                        }
                    }
                });
            });
            ui.painter().vline(x - 4.0, area.y_range(), Stroke::new(1.0, pal.line.gamma_multiply(0.6)));
        }
    }

    pub fn trash_view(&mut self, ui: &mut Ui, pal: &Palette) {
        let size = self.set.font;
        ui.horizontal(|ui| {
            ui.label(text::job(self.t("Recycle Bin", "سطل بازیافت"), size + 6.0, pal.text));
            ui.label(text::job(&self.trash.len().to_string(), size, pal.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = |ui: &mut Ui, s: &str, enabled: bool| ui.add_enabled(enabled, egui::Button::new(text::job(s, size, pal.text))).clicked();
                let any = !self.trash_selected.is_empty();
                let chosen: Vec<usize> = self.trash_selected.iter().copied().collect();
                if button(ui, self.t("Empty bin", "خالی کردن سطل"), !self.trash.is_empty()) {
                    self.dialog = Some(Dialog::Purge(vec![]));
                }
                if button(ui, self.t("Delete forever", "حذف همیشگی"), any) {
                    self.dialog = Some(Dialog::Purge(chosen.clone()));
                }
                if button(ui, self.t("Restore", "بازیابی"), any) {
                    self.restore_trash(chosen);
                }
            });
        });
        ui.add_space(6.0);
        if self.trash.is_empty() {
            ui.vertical_centered(|ui| ui.label(text::job(self.t("The Recycle Bin is empty", "سطل بازیافت خالی است"), size + 2.0, pal.dim)));
            return;
        }
        let row = self.set.row + 6.0;
        let command = ui.input(|i| i.modifiers.command);
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt("trash").auto_shrink(false).show_rows(ui, row, self.trash.len(), |ui, range| {
            for n in range {
                let item = &self.trash[n];
                let (line, r) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                let on = self.trash_selected.contains(&n);
                if on || r.hovered() {
                    ui.painter().rect_filled(line, CornerRadius::same(self.set.radius as u8), if on { pal.accent.gamma_multiply(0.2) } else { pal.hover });
                }
                if on {
                    ui.painter().rect_stroke(line, CornerRadius::same(self.set.radius as u8), Stroke::new(1.0, pal.accent.gamma_multiply(0.7)), StrokeKind::Inside);
                }
                let name = item.name.to_string_lossy().into_owned();
                let ext = std::path::Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                let (icon, color) = if ext.is_empty() { (Icon::File, pal.dim) } else { icons::for_file(&ext) };
                icons::paint(ui.painter(), Rect::from_center_size(pos2(line.left() + 16.0, line.center().y), vec2(17.0, 17.0)), icon, color);
                let w = line.width();
                let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(item.time_deleted.max(0) as u64);
                write(ui.painter(), pos2(line.left() + 34.0, line.center().y), &name, size, pal.text, w * 0.38);
                write(ui.painter(), pos2(line.left() + w * 0.45, line.center().y), &item.original_parent.display().to_string(), size - 2.0, pal.dim, w * 0.33);
                write(ui.painter(), pos2(line.right() - 140.0, line.center().y), &theme::date(Some(when), self.set.jalali), size - 2.0, pal.dim, 138.0);
                if r.clicked() {
                    if !command {
                        self.trash_selected.clear();
                        self.trash_selected.insert(n);
                    } else if !self.trash_selected.remove(&n) {
                        self.trash_selected.insert(n);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_covers_the_area_by_weight() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
        let mut out = vec![];
        split_map(area, &[60.0, 30.0, 10.0], &mut out);
        let total: f32 = out.iter().map(|r| r.area()).sum();
        assert_eq!(out.len(), 3);
        assert!((total - 5000.0).abs() < 1.0 && (out[0].area() - 3000.0).abs() < 1.0);
    }
}
