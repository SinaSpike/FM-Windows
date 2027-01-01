//! صفحه‌های کارایی، تاریخچه، سرویس‌ها، شروع خودکار و اتصال‌ها.
use super::{App, CPU, DISK, GPU, HISTORY, MEMORY, NETWORK, Page, badge, rate, spark, write};
use crate::{
    procs::{self, Connection, Service, Startup},
    shared, text,
    theme::human_size,
};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct State {
    /// کدام منبع در صفحه‌ی کارایی
    pub resource: usize,
    /// معیار و لحظه‌ی انتخاب‌شده در تاریخچه
    metric: usize,
    moment: Option<chrono::DateTime<chrono::Local>>,
    services: Vec<Service>,
    startup: Vec<Startup>,
    connections: Vec<Connection>,
    read: Option<Instant>,
    listening_only: bool,
}

impl State {
    pub fn enter(&mut self, page: Page) {
        match page {
            Page::Services => self.services = sorted_services(),
            Page::Startup => self.startup = procs::startup(),
            Page::Connections => self.read = None,
            _ => {}
        }
    }
}

fn sorted_services() -> Vec<Service> {
    let mut list = procs::services();
    list.sort_by_key(|s| (!s.running, s.title.to_lowercase()));
    list
}

/// کاشی عدد و عنوان
fn tile(ui: &mut Ui, app: &App, name: &str, value: &str) {
    let pal = &app.theme.pal;
    let galley = ui.painter().layout_job(text::job(value, 19.0, pal.text));
    let title = ui.painter().layout_job(text::job(name, 11.0, pal.dim));
    let (r, _) = ui.allocate_exact_size(vec2(galley.size().x.max(title.size().x).max(96.0) + 20.0, 54.0), Sense::hover());
    ui.painter().rect_filled(r, 10.0, pal.card);
    ui.painter().galley(r.min + vec2(10.0, 6.0), title, pal.dim);
    ui.painter().galley(r.min + vec2(10.0, 24.0), galley, pal.text);
}

fn big_graph(ui: &mut Ui, app: &App, height: f32, series: &[(&VecDeque<f32>, Color32)], max: f32, top: &str) {
    let pal = &app.theme.pal;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.rect_filled(r, 12.0, pal.card);
    let plot = Rect::from_min_max(r.min + vec2(10.0, 26.0), r.max - vec2(10.0, 10.0));
    for i in 0..=4 {
        p.hline(plot.x_range(), plot.top() + plot.height() * i as f32 / 4.0, Stroke::new(1.0, pal.line.gamma_multiply(0.5)));
    }
    for (i, (values, color)) in series.iter().enumerate() {
        spark(&p, plot, values, max, *color, i == 0);
    }
    write(&p, r.right_top() + vec2(-12.0, 13.0), Align2::RIGHT_CENTER, top, 11.5, pal.dim);
    write(&p, r.left_top() + vec2(12.0, 13.0), Align2::LEFT_CENTER, &format!("{HISTORY} {}", app.theme.t("samples", "نمونه")), 11.5, pal.dim);
}

impl App {
    pub(super) fn performance(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let s = self.now.clone();
        let mut resources: Vec<(usize, &str, Color32, String, &VecDeque<f32>, f32)> = vec![];
        let peak = |a: &VecDeque<f32>, b: &VecDeque<f32>| a.iter().chain(b).fold(100_000.0f32, |x, y| x.max(*y)) * 1.15;
        let (disk_top, net_top) = (peak(&self.series.read, &self.series.write), peak(&self.series.down, &self.series.up));
        resources.push((0, self.theme.t("CPU", "پردازنده"), CPU, format!("{:.0} %", s.cpu), &self.series.cpu, 100.0));
        resources.push((1, self.theme.t("Memory", "حافظه"), MEMORY, format!("{:.0} %", s.memory_percent()), &self.series.memory, 100.0));
        resources.push((2, self.theme.t("Disk", "دیسک"), DISK, rate((s.read() + s.write()) as f32), &self.series.read, disk_top));
        resources.push((3, self.theme.t("Network", "شبکه"), NETWORK, rate(s.down() + s.up()), &self.series.down, net_top));
        if let Some(gpu) = s.counters.gpu {
            resources.push((4, "GPU", GPU, format!("{gpu:.0} %"), &self.series.gpu, 100.0));
        }
        if !resources.iter().any(|r| r.0 == self.pages.resource) {
            self.pages.resource = 0;
        }
        let mut chosen = self.pages.resource;
        egui::Panel::left("resources").resizable(false).exact_size(200.0).show(ui, |ui| {
            ui.add_space(4.0);
            for (n, name, color, value, history, max) in &resources {
                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 68.0), Sense::click());
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                p.rect_filled(r, 10.0, if chosen == *n { color.gamma_multiply(0.16) } else if response.hovered() { pal.hover } else { pal.card });
                if chosen == *n {
                    p.rect_stroke(r, 10.0, Stroke::new(1.0, color.gamma_multiply(0.7)), StrokeKind::Inside);
                }
                let mini = Rect::from_min_size(r.min + vec2(8.0, 10.0), vec2(64.0, 48.0));
                spark(&p, mini, history, *max, *color, true);
                write(&p, r.min + vec2(82.0, 24.0), Align2::LEFT_CENTER, name, 14.0, pal.text);
                write(&p, r.min + vec2(82.0, 46.0), Align2::LEFT_CENTER, value, 12.0, pal.dim);
                if response.clicked() {
                    chosen = *n;
                }
                ui.add_space(2.0);
            }
        });
        self.pages.resource = chosen;

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let (title, detail) = match chosen {
                    0 => (self.theme.t("CPU", "پردازنده"), s.brand.clone()),
                    1 => (self.theme.t("Memory", "حافظه"), human_size(s.total)),
                    2 => (self.theme.t("Disk", "دیسک"), format!("{}  ·  {}", self.theme.t("yellow: read", "زرد: خواندن"), self.theme.t("orange: write", "نارنجی: نوشتن"))),
                    3 => (self.theme.t("Network", "شبکه"), format!("{}  ·  {}", self.theme.t("green: download", "سبز: دریافت"), self.theme.t("blue: upload", "آبی: ارسال"))),
                    _ => ("GPU", String::new()),
                };
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(text::job(title, 24.0, pal.text)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.add(egui::Label::new(text::job(&detail, 13.0, pal.dim)).truncate()));
                });
                let height = 230.0;
                let series = &self.series;
                let orange = Color32::from_rgb(249, 115, 22);
                match chosen {
                    0 => big_graph(ui, self, height, &[(&series.cpu, CPU)], 100.0, "100 %"),
                    1 => big_graph(ui, self, height, &[(&series.memory, MEMORY)], 100.0, &human_size(s.total)),
                    2 => big_graph(ui, self, height, &[(&series.read, DISK), (&series.write, orange)], disk_top, &rate(disk_top)),
                    3 => big_graph(ui, self, height, &[(&series.down, NETWORK), (&series.up, CPU)], net_top, &rate(net_top)),
                    _ => big_graph(ui, self, height, &[(&series.gpu, GPU)], 100.0, "100 %"),
                }
                ui.add_space(8.0);
                let threads: u64 = s.procs.iter().map(|p| p.threads as u64).sum();
                let handles: u64 = s.procs.iter().map(|p| p.handles as u64).sum();
                let t = |en: &'static str, fa: &'static str| if self.theme.set.persian { fa } else { en };
                let tiles: Vec<(&str, String)> = match chosen {
                    0 => {
                        let speed = s.frequency as f32 * s.counters.performance.unwrap_or(100.0) / 100.0;
                        vec![(t("Utilization", "مصرف"), format!("{:.0} %", s.cpu)), (t("Speed", "سرعت"), format!("{:.2} GHz", speed / 1000.0)), (t("Base speed", "سرعت پایه"), format!("{:.2} GHz", s.frequency as f32 / 1000.0)), (t("Processes", "پردازش‌ها"), s.procs.len().to_string()), (t("Threads", "رشته‌ها"), threads.to_string()), ("Handles", handles.to_string()), (t("Logical processors", "پردازنده‌ی منطقی"), s.cores.len().to_string())]
                    }
                    1 => vec![(t("In use", "در حال استفاده"), human_size(s.used)), (t("Available", "در دسترس"), human_size(s.total.saturating_sub(s.used))), (t("Total", "کل"), human_size(s.total)), (t("Page file used", "فایل صفحه"), format!("{} / {}", human_size(s.swap_used), human_size(s.swap_total)))],
                    2 => {
                        let mut v = vec![(t("Read", "خواندن"), rate(s.read() as f32)), (t("Write", "نوشتن"), rate(s.write() as f32))];
                        if let Some(a) = s.counters.disk_active {
                            v.push((t("Active time", "زمان فعال"), format!("{a:.0} %")));
                        }
                        v
                    }
                    3 => vec![(t("Download", "دریافت"), rate(s.down())), (t("Upload", "ارسال"), rate(s.up()))],
                    _ => {
                        let mut v = vec![(t("Utilization", "مصرف"), format!("{:.0} %", s.counters.gpu.unwrap_or(0.0)))];
                        if let Some(m) = s.counters.gpu_memory {
                            v.push((t("Dedicated memory in use", "حافظه‌ی اختصاصی"), human_size(m)));
                        }
                        v
                    }
                };
                ui.horizontal_wrapped(|ui| {
                    for (name, value) in tiles {
                        tile(ui, self, name, &value);
                    }
                });
                ui.add_space(10.0);
                match chosen {
                    0 => {
                        ui.add(egui::Label::new(text::job(self.theme.t("Logical processors", "پردازنده‌های منطقی"), 13.0, pal.dim)));
                        let columns = ((ui.available_width() / 130.0) as usize).clamp(1, self.series.cores.len().max(1));
                        let each = (ui.available_width() - 6.0 * (columns - 1) as f32) / columns as f32;
                        for row in self.series.cores.chunks(columns).enumerate() {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for (i, core) in row.1.iter().enumerate() {
                                    let (r, _) = ui.allocate_exact_size(vec2(each, 62.0), Sense::hover());
                                    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                                    p.rect_filled(r, 8.0, pal.card);
                                    spark(&p, Rect::from_min_max(r.min + vec2(1.0, 18.0), r.max - vec2(1.0, 2.0)), core, 100.0, CPU, true);
                                    let label = format!("{}  ·  {:.0} %", row.0 * columns + i, core.back().copied().unwrap_or(0.0));
                                    write(&p, r.min + vec2(8.0, 10.0), Align2::LEFT_CENTER, &label, 11.0, pal.dim);
                                }
                            });
                        }
                    }
                    2 => {
                        for v in &s.volumes {
                            let used = 1.0 - v.free as f32 / v.total.max(1) as f32;
                            let text = format!("{}   {} {} {}", v.name, human_size(v.free), self.theme.t("free of", "آزاد از"), human_size(v.total));
                            ui.add(egui::ProgressBar::new(used).fill(DISK.gamma_multiply(0.6)).text(text));
                        }
                    }
                    3 => {
                        for (name, down, up) in &s.adapters {
                            ui.add(egui::Label::new(text::job(&format!("{name}     ↓ {}     ↑ {}", rate(*down), rate(*up)), 13.0, pal.text)));
                        }
                    }
                    _ => {}
                }
            });
        });
    }

    pub(super) fn history(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let colors = [CPU, MEMORY, DISK, NETWORK, GPU];
        ui.add(egui::Label::new(text::job(
            self.theme.t("Since this window was opened (up to one hour). Click the graph to see what was busy at that moment.", "از وقتی این پنجره باز شده (حداکثر یک ساعت). روی نمودار کلیک کنید تا ببینید آن لحظه چه چیزی شلوغ بوده."),
            12.0,
            pal.dim,
        )).wrap());
        ui.horizontal(|ui| {
            let names = [self.theme.t("CPU", "پردازنده"), self.theme.t("Memory", "حافظه"), self.theme.t("Disk", "دیسک"), self.theme.t("Network", "شبکه"), "GPU"];
            let count = if self.now.counters.gpu.is_some() { 5 } else { 4 };
            for (i, name) in names.iter().take(count).enumerate() {
                ui.selectable_value(&mut self.pages.metric, i, *name);
            }
            if self.pages.moment.is_some() && ui.button(self.theme.t("Back to now", "برگشت به حالا")).clicked() {
                self.pages.moment = None;
            }
        });
        let metric = self.pages.metric;
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(r);
        p.rect_filled(r, 12.0, pal.card);
        let plot = Rect::from_min_max(r.min + vec2(10.0, 24.0), r.max - vec2(10.0, 22.0));
        let count = self.log.len();
        let max = if metric == 2 || metric == 3 { self.log.iter().fold(100_000.0f32, |a, m| a.max(m.values[metric])) * 1.1 } else { 100.0 };
        // دست‌کم دو دقیقه پهنا تا اول کار نمودار کش نیاید
        let span = count.max(120);
        let x = |i: usize| plot.left() + (i + span - count) as f32 / (span - 1) as f32 * plot.width();
        let points: Vec<Pos2> = self.log.iter().enumerate().map(|(i, m)| pos2(x(i), plot.bottom() - (m.values[metric] / max).clamp(0.0, 1.0) * plot.height())).collect();
        p.line(points, Stroke::new(1.5, colors[metric]));
        let top = if metric == 2 || metric == 3 { rate(max) } else { "100 %".into() };
        write(&p, r.right_top() + vec2(-12.0, 12.0), Align2::RIGHT_CENTER, &top, 11.0, pal.dim);
        if let Some(first) = self.log.front() {
            write(&p, pos2(x(0), r.bottom() - 11.0), if count < span { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER }, &first.at.format("%H:%M:%S").to_string(), 11.0, pal.dim);
        }
        if let Some(at) = response.interact_pointer_pos()
            && (response.clicked() || response.dragged())
        {
            let i = (((at.x - plot.left()) / plot.width()) * (span - 1) as f32).round() as isize - (span - count) as isize;
            self.pages.moment = self.log.get(i.clamp(0, count.saturating_sub(1) as isize) as usize).map(|m| m.at);
        }
        let index = self.pages.moment.and_then(|at| self.log.iter().position(|m| m.at == at)).unwrap_or_else(|| count.saturating_sub(1));
        let Some(moment) = self.log.get(index) else { return };
        p.vline(x(index), plot.y_range(), Stroke::new(1.0, pal.text.gamma_multiply(0.6)));

        ui.add_space(8.0);
        let heading = format!("{}   ·   CPU {:.0} %   {} {:.0} %   {} {}   {} {}", moment.at.format("%H:%M:%S"), moment.values[0], self.theme.t("Memory", "حافظه"), moment.values[1], self.theme.t("Disk", "دیسک"), rate(moment.values[2]), self.theme.t("Network", "شبکه"), rate(moment.values[3]));
        ui.add(egui::Label::new(text::job(&heading, 14.0, pal.text)));
        ui.add_space(4.0);
        let lists: [(&str, Color32, Vec<(&str, String, f32)>); 3] = [
            (self.theme.t("Top CPU", "بیشترین پردازنده"), CPU, moment.top_cpu.iter().map(|(n, v)| (n.as_str(), format!("{v:.1} %"), v / moment.top_cpu[0].1.max(0.001))).collect()),
            (self.theme.t("Top memory", "بیشترین حافظه"), MEMORY, moment.top_memory.iter().map(|(n, v)| (n.as_str(), human_size(*v), *v as f32 / moment.top_memory[0].1.max(1) as f32)).collect()),
            (self.theme.t("Top disk", "بیشترین دیسک"), DISK, moment.top_disk.iter().map(|(n, v)| (n.as_str(), rate(*v as f32), *v as f32 / moment.top_disk[0].1.max(1) as f32)).collect()),
        ];
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.columns(3, |columns| {
                for (ui, (title, color, rows)) in columns.iter_mut().zip(lists) {
                    ui.add(egui::Label::new(text::job(title, 12.0, pal.dim)));
                    for (name, value, share) in rows {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                        p.rect_filled(r.shrink(1.0), 5.0, pal.card);
                        p.rect_filled(Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2((r.width() - 2.0) * share, r.height() - 2.0)), 5.0, color.gamma_multiply(0.22));
                        write(&p.with_clip_rect(Rect::from_min_max(r.min, r.max - vec2(82.0, 0.0)).intersect(p.clip_rect())), r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, name, 12.5, pal.text);
                        write(&p, r.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, &value, 12.0, pal.text);
                    }
                }
            });
        });
    }

    pub(super) fn services(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let needle = self.filter.to_lowercase();
        let shown: Vec<Service> = self.pages.services.iter().filter(|s| needle.is_empty() || s.title.to_lowercase().contains(&needle) || s.name.to_lowercase().contains(&needle) || s.pid.to_string() == needle).cloned().collect();
        ui.horizontal(|ui| {
            let running = self.pages.services.iter().filter(|s| s.running).count();
            ui.add(egui::Label::new(text::job(&format!("{running} {} / {}", self.theme.t("running", "در حال اجرا"), self.pages.services.len()), 13.0, pal.text)));
            if ui.button(self.theme.t("Refresh", "تازه‌سازی")).clicked() {
                self.pages.services = sorted_services();
            }
            if ui.button(self.theme.t("Open Windows Services", "سرویس‌های ویندوز")).clicked() {
                let _ = crate::sys::open("services.msc");
            }
        });
        let mut act = None;
        let width = ui.available_width() - 12.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 40.0, shown.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for s in &shown[range] {
                let (r, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                if response.contains_pointer() {
                    p.rect_filled(r, 6.0, pal.hover);
                }
                p.circle_filled(r.left_center() + vec2(12.0, 0.0), 4.0, if s.running { NETWORK } else { pal.dim.gamma_multiply(0.5) });
                let text_area = p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 290.0, r.bottom())).intersect(p.clip_rect()));
                write(&text_area, r.min + vec2(26.0, 12.0), Align2::LEFT_CENTER, &s.title, 13.5, pal.text);
                write(&text_area, r.min + vec2(26.0, 29.0), Align2::LEFT_CENTER, &s.name, 11.0, pal.dim);
                if s.pid > 0 {
                    write(&p, pos2(r.right() - 230.0, r.center().y), Align2::RIGHT_CENTER, &format!("PID {}", s.pid), 12.0, pal.dim);
                }
                write(&p, pos2(r.right() - 140.0, r.center().y), Align2::RIGHT_CENTER, s.start, 12.0, pal.dim);
                let button = Rect::from_min_size(pos2(r.right() - 96.0, r.top() + 7.0), vec2(86.0, 26.0));
                let label = if s.running { self.theme.t("Stop", "توقف") } else { self.theme.t("Start", "اجرا") };
                if s.start != "Disabled" && ui.put(button, egui::Button::new(label)).clicked() {
                    act = Some((s.name.clone(), !s.running));
                }
            }
        });
        if let Some((name, start)) = act {
            let message = match procs::control_service(&name, start) {
                Ok(()) => format!("{name}: {}", if start { self.theme.t("start requested", "درخواست اجرا شد") } else { self.theme.t("stop requested", "درخواست توقف شد") }),
                Err(e) => format!("{name}: {e}"),
            };
            self.say(message);
            std::thread::sleep(Duration::from_millis(250));
            self.pages.services = sorted_services();
        }
    }

    pub(super) fn startup(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let needle = self.filter.to_lowercase();
        ui.horizontal(|ui| {
            let on = self.pages.startup.iter().filter(|s| s.enabled).count();
            ui.add(egui::Label::new(text::job(&format!("{on} {} / {}", self.theme.t("enabled", "روشن"), self.pages.startup.len()), 13.0, pal.text)));
            if ui.button(self.theme.t("Refresh", "تازه‌سازی")).clicked() {
                self.pages.startup = procs::startup();
            }
            if ui.button(self.theme.t("Windows Settings", "تنظیمات ویندوز")).clicked() {
                let _ = crate::sys::open("ms-settings:startupapps");
            }
        });
        let mut act = None;
        let list = self.pages.startup.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for item in list.iter().filter(|s| needle.is_empty() || s.name.to_lowercase().contains(&needle) || s.command.to_lowercase().contains(&needle)) {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 52.0), Sense::hover());
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                p.rect_filled(r.shrink(2.0), 10.0, pal.card);
                let exe = procs::command_exe(&item.command);
                self.icon(ui, Rect::from_center_size(r.left_center() + vec2(26.0, 0.0), vec2(26.0, 26.0)), exe.as_ref());
                let text_area = p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 130.0, r.bottom())).intersect(p.clip_rect()));
                let name = write(&text_area, r.min + vec2(50.0, 18.0), Align2::LEFT_CENTER, item.name.trim_end_matches(".lnk"), 14.0, pal.text);
                badge(&text_area, pos2(name.right() + 10.0, name.center().y), item.source.label(), pal.dim);
                write(&text_area, r.min + vec2(50.0, 36.0), Align2::LEFT_CENTER, &item.command, 11.0, pal.dim);
                let button = Rect::from_min_size(pos2(r.right() - 112.0, r.top() + 12.0), vec2(100.0, 28.0));
                let label = if item.enabled { self.theme.t("Enabled", "روشن") } else { self.theme.t("Disabled", "خاموش") };
                let widget = egui::Button::new(label).fill(if item.enabled { NETWORK.gamma_multiply(0.22) } else { pal.hover });
                let response = ui.add_enabled_ui(item.source.editable(), |ui| ui.put(button, widget)).inner;
                if response.clicked() {
                    act = Some((item.clone(), !item.enabled));
                }
                response.on_disabled_hover_text(self.theme.t("Needs administrator: use Windows Settings", "دسترسی مدیر می‌خواهد: از تنظیمات ویندوز"));
            }
        });
        if let Some((item, enabled)) = act {
            if let Err(e) = procs::set_startup(&item, enabled) {
                self.say(format!("{}: {e}", item.name));
            }
            self.pages.startup = procs::startup();
        }
    }

    pub(super) fn connections(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        if self.pages.read.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.pages.read = Some(Instant::now());
            self.pages.connections = procs::connections();
            self.pages.connections.sort_by_key(|c| (c.state != "Established", c.state != "Listening", c.local_port));
        }
        let names: std::collections::HashMap<u32, (String, Option<std::path::PathBuf>)> = self.now.procs.iter().map(|p| (p.pid, (p.name.clone(), p.exe.clone()))).collect();
        let needle = self.filter.to_lowercase();
        let listening = self.pages.listening_only;
        let shown: Vec<Connection> = self
            .pages
            .connections
            .iter()
            .filter(|c| !listening || c.state == "Listening")
            .filter(|c| {
                needle.is_empty()
                    || c.local_port.to_string() == needle
                    || c.remote.is_some_and(|r| r.1.to_string() == needle || r.0.to_string().contains(&needle))
                    || names.get(&c.pid).is_some_and(|n| n.0.to_lowercase().contains(&needle))
                    || c.pid.to_string() == needle
            })
            .cloned()
            .collect();
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(text::job(&format!("{} {}", shown.len(), self.theme.t("connections", "اتصال")), 13.0, pal.text)));
            ui.checkbox(&mut self.pages.listening_only, self.theme.t("Listening ports only", "فقط درگاه‌های باز"));
            ui.add(egui::Label::new(text::job(self.theme.t("Search a port number to find who uses it.", "شماره‌ی درگاه را جست‌وجو کنید تا ببینید دست کیست."), 12.0, pal.dim)));
        });
        let width = ui.available_width() - 12.0;
        let columns = [(self.theme.t("Process", "برنامه"), 0.30), (self.theme.t("Protocol", "پروتکل"), 0.08), (self.theme.t("Local address", "نشانی این رایانه"), 0.22), (self.theme.t("Remote address", "نشانی مقابل"), 0.26), (self.theme.t("State", "وضعیت"), 0.14)];
        let (head, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
        let mut x = head.left();
        for (title, share) in columns {
            write(ui.painter(), pos2(x + 8.0, head.center().y), Align2::LEFT_CENTER, title, 11.5, pal.dim);
            x += width * share;
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, pal.line));
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 30.0, shown.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for c in &shown[range] {
                let (r, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                if response.hovered() {
                    p.rect_filled(r, 6.0, pal.hover);
                }
                let (name, exe) = names.get(&c.pid).cloned().unwrap_or_else(|| (if c.pid == 0 { "—".into() } else { format!("PID {}", c.pid) }, None));
                let address = |ip: std::net::IpAddr, port: u16| if ip.is_ipv6() { format!("[{ip}]:{port}") } else { format!("{ip}:{port}") };
                let values = [
                    name.clone(),
                    if c.udp { "UDP".into() } else { "TCP".into() },
                    address(c.local, c.local_port),
                    c.remote.map_or_else(|| "—".into(), |(ip, port)| address(ip, port)),
                    c.state.to_owned(),
                ];
                let mut x = r.left();
                for (i, (value, (_, share))) in values.iter().zip(columns).enumerate() {
                    let cell = Rect::from_min_size(pos2(x, r.top()), vec2(width * share, r.height()));
                    let cp = p.with_clip_rect(cell.intersect(p.clip_rect()));
                    let mut left = x + 8.0;
                    if i == 0 {
                        self.icon(ui, Rect::from_center_size(pos2(x + 16.0, r.center().y), vec2(16.0, 16.0)), exe.as_ref());
                        left += 22.0;
                    }
                    let color = if i == 4 && c.state == "Established" { NETWORK } else if i == 0 { pal.text } else { pal.dim };
                    write(&cp, pos2(left, r.center().y), Align2::LEFT_CENTER, value, 12.5, color);
                    x += width * share;
                }
                response.context_menu(|ui| {
                    if ui.button(self.theme.t("Copy", "کپی")).clicked() {
                        ui.ctx().copy_text(values.join("  "));
                        ui.close();
                    }
                    if let Some(dir) = exe.as_ref().and_then(|e| e.parent())
                        && ui.button(self.theme.t("Open file location", "باز کردن پوشه‌ی برنامه")).clicked()
                    {
                        let _ = shared::launch(&[&dir.to_string_lossy()]);
                        ui.close();
                    }
                });
            }
        });
    }
}
