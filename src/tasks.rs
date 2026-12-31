//! Task Manager سبک: پردازش‌ها، کارایی و برنامه‌های شروع خودکار.
use crate::{
    shared::{self, Theme},
    text,
    theme::human_size,
};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    time::{Duration, Instant},
};
use sysinfo::{Disks, Networks, Pid, ProcessesToUpdate, System};

const HISTORY: usize = 90;

#[derive(Clone)]
pub struct Row {
    pub pid: Pid,
    pub parent: Option<Pid>,
    pub name: String,
    pub exe: Option<PathBuf>,
    pub cpu: f32,
    pub mem: u64,
    pub disk: u64,
    pub count: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Processes,
    Performance,
    Startup,
}

#[derive(Clone, Copy, PartialEq)]
enum By {
    Name,
    Pid,
    Cpu,
    Mem,
    Disk,
}

struct App {
    theme: Theme,
    sys: System,
    nets: Networks,
    disks: Disks,
    rows: Vec<Row>,
    last: Instant,
    every: f32,
    page: Page,
    by: By,
    descending: bool,
    grouped: bool,
    filter: String,
    selected: Option<Pid>,
    confirm: Option<(Vec<Pid>, String)>,
    note: String,
    cpu: VecDeque<f32>,
    ram: VecDeque<f32>,
    down: VecDeque<f32>,
    up: VecDeque<f32>,
    startup: Vec<(String, String)>,
}

pub fn run() -> eframe::Result {
    shared::run("FM Task Manager", [980.0, 680.0], |ctx| {
        let failed = "system information is not available";
        let mut app = App {
            theme: Theme::new(ctx),
            sys: System::new().expect(failed),
            nets: Networks::new_with_refreshed_list().expect(failed),
            disks: Disks::new_with_refreshed_list().expect(failed),
            rows: vec![],
            last: Instant::now(),
            every: 1.5,
            page: Page::Processes,
            by: By::Cpu,
            descending: true,
            grouped: true,
            filter: String::new(),
            selected: None,
            confirm: None,
            note: String::new(),
            cpu: VecDeque::new(),
            ram: VecDeque::new(),
            down: VecDeque::new(),
            up: VecDeque::new(),
            startup: startup_items(),
        };
        app.refresh(1.0);
        Box::new(app)
    })
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    q.push_back(v);
    while q.len() > HISTORY {
        q.pop_front();
    }
}

/// پردازش‌های هم‌نام را یک ردیف می‌کند.
pub fn group(rows: &[Row]) -> Vec<Row> {
    let mut map: HashMap<&str, Row> = HashMap::new();
    for r in rows {
        map.entry(&r.name)
            .and_modify(|g| {
                g.cpu += r.cpu;
                g.mem += r.mem;
                g.disk += r.disk;
                g.count += 1;
                g.pid = g.pid.min(r.pid);
            })
            .or_insert_with(|| r.clone());
    }
    map.into_values().collect()
}

#[cfg(windows)]
fn startup_items() -> Vec<(String, String)> {
    use crate::sys::reg::{Hive, values};
    let key = r"Software\Microsoft\Windows\CurrentVersion\Run";
    [values(Hive::User, key), values(Hive::Machine, key)].concat()
}

#[cfg(not(windows))]
fn startup_items() -> Vec<(String, String)> {
    vec![]
}

impl App {
    fn refresh(&mut self, seconds: f32) {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys.refresh_processes(ProcessesToUpdate::All, true);
        self.nets.refresh(true);
        self.disks.refresh(true);
        let cores = self.sys.cpus().len().max(1) as f32;
        self.rows = self
            .sys
            .processes()
            .values()
            // روی لینوکس رشته‌ها هم پردازش حساب می‌شوند
            .filter(|p| p.thread_kind().is_none())
            .map(|p| {
                let d = p.disk_usage();
                Row {
                    pid: p.pid(),
                    parent: p.parent(),
                    name: p.name().to_string_lossy().into_owned(),
                    exe: p.exe().map(PathBuf::from),
                    cpu: p.cpu_usage() / cores,
                    mem: p.memory(),
                    disk: ((d.read_bytes + d.written_bytes) as f32 / seconds.max(0.1)) as u64,
                    count: 1,
                }
            })
            .collect();
        push(&mut self.cpu, self.sys.global_cpu_usage());
        push(&mut self.ram, self.sys.used_memory() as f32 / self.sys.total_memory().max(1) as f32 * 100.0);
        let (mut rx, mut tx) = (0, 0);
        for n in self.nets.values() {
            rx += n.received();
            tx += n.transmitted();
        }
        push(&mut self.down, rx as f32 / seconds.max(0.1));
        push(&mut self.up, tx as f32 / seconds.max(0.1));
    }

    fn shown(&self) -> Vec<Row> {
        let mut rows = if self.grouped { group(&self.rows) } else { self.rows.clone() };
        let needle = self.filter.to_lowercase();
        rows.retain(|r| needle.is_empty() || r.name.to_lowercase().contains(&needle) || r.pid.to_string() == needle);
        rows.sort_by(|a, b| {
            let o = match self.by {
                By::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                By::Pid => a.pid.cmp(&b.pid),
                By::Cpu => a.cpu.total_cmp(&b.cpu),
                By::Mem => a.mem.cmp(&b.mem),
                By::Disk => a.disk.cmp(&b.disk),
            };
            if self.descending { o.reverse() } else { o }.then(a.pid.cmp(&b.pid))
        });
        rows
    }

    /// پردازش‌هایی که «پایان» روی آن‌ها اثر می‌کند.
    fn targets(&self, row: &Row, tree: bool) -> Vec<Pid> {
        let mut out: Vec<Pid> = if self.grouped { self.rows.iter().filter(|r| r.name == row.name).map(|r| r.pid).collect() } else { vec![row.pid] };
        if tree {
            let mut i = 0;
            while i < out.len() {
                let parent = out[i];
                for r in &self.rows {
                    if r.parent == Some(parent) && !out.contains(&r.pid) {
                        out.push(r.pid);
                    }
                }
                i += 1;
            }
        }
        out.retain(|p| p.as_u32() != std::process::id() && p.as_u32() > 4);
        out
    }

    fn kill(&mut self, pids: &[Pid]) {
        let failed = pids.iter().filter(|p| self.sys.process(**p).is_some_and(|p| !p.kill())).count();
        self.note = if failed == 0 {
            String::new()
        } else {
            format!("{failed} {}", self.theme.t("process(es) could not be ended (needs administrator)", "پردازش بسته نشد (دسترسی مدیر لازم است)"))
        };
    }

    fn table(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let size = self.theme.set.font;
        let rows = self.shown();
        let h = self.theme.set.row.max(24.0);
        let width = ui.available_width();
        let cols = [(By::Name, self.theme.t("Name", "نام"), width - 390.0), (By::Pid, "PID", 80.0), (By::Cpu, "CPU", 80.0), (By::Mem, self.theme.t("Memory", "حافظه"), 110.0), (By::Disk, self.theme.t("Disk", "دیسک"), 120.0)];
        let (head, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let mut x = head.left();
        for (by, title, w) in cols {
            let r = Rect::from_min_size(pos2(x, head.top()), vec2(w, h));
            if ui.interact(r, ui.scope_id().with(title), Sense::click()).clicked() {
                if self.by == by {
                    self.descending = !self.descending;
                } else {
                    (self.by, self.descending) = (by, !matches!(by, By::Name | By::Pid));
                }
            }
            let arrow = if self.by != by { "" } else if self.descending { " ⏷" } else { " ⏶" };
            ui.painter().text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("{title}{arrow}"), FontId::proportional(size), pal.dim);
            x += w;
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, pal.line));
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in &rows[range] {
                let (rect, response) = ui.allocate_exact_size(vec2(width, h), Sense::click());
                let radius = self.theme.set.radius.min(h / 2.0);
                if self.selected == Some(row.pid) {
                    ui.painter().rect_filled(rect, radius, pal.accent.gamma_multiply(0.3));
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, radius, pal.hover);
                }
                if response.clicked() || response.secondary_clicked() {
                    self.selected = Some(row.pid);
                }
                let heat = |v: f32| pal.accent.gamma_multiply(v.clamp(0.0, 1.0) * 0.45);
                let total = self.sys.total_memory().max(1) as f32;
                let name = if row.count > 1 { format!("{}  ({})", row.name, row.count) } else { row.name.clone() };
                let values = [
                    (name, Color32::TRANSPARENT),
                    (row.pid.to_string(), Color32::TRANSPARENT),
                    (format!("{:.1} %", row.cpu), heat(row.cpu / 25.0)),
                    (human_size(row.mem), heat(row.mem as f32 / total * 6.0)),
                    (if row.disk == 0 { "—".into() } else { format!("{}/s", human_size(row.disk)) }, heat(row.disk as f32 / 20e6)),
                ];
                let mut x = rect.left();
                for ((value, fill), (_, _, w)) in values.into_iter().zip(cols) {
                    let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, h)).shrink2(vec2(2.0, 1.0));
                    ui.painter().rect_filled(cell, 3.0, fill);
                    let galley = ui.painter().layout_job(text::job(&value, size, pal.text));
                    ui.painter().with_clip_rect(cell).galley(pos2(cell.left() + 6.0, cell.center().y - galley.size().y / 2.0), galley, pal.text);
                    x += w;
                }
                response.context_menu(|ui| {
                    if ui.button(self.theme.t("End task", "پایان کار")).clicked() {
                        self.confirm = Some((self.targets(row, false), row.name.clone()));
                        ui.close();
                    }
                    if ui.button(self.theme.t("End process tree", "پایان با زیرمجموعه‌ها")).clicked() {
                        self.confirm = Some((self.targets(row, true), row.name.clone()));
                        ui.close();
                    }
                    if let Some(exe) = &row.exe {
                        if ui.button(self.theme.t("Open file location", "باز کردن پوشه‌ی برنامه")).clicked() {
                            if let Some(dir) = exe.parent() {
                                let _ = shared::launch(&[&dir.to_string_lossy()]);
                            }
                            ui.close();
                        }
                        if ui.button(self.theme.t("Copy path", "کپی مسیر")).clicked() {
                            ui.ctx().copy_text(exe.display().to_string());
                            ui.close();
                        }
                    }
                });
            }
        });
    }

    fn graph(&self, ui: &mut Ui, title: String, values: &[&VecDeque<f32>], max: f32, height: f32) {
        let pal = &self.theme.pal;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, self.theme.set.radius, pal.card);
        p.text(rect.left_top() + vec2(12.0, 8.0), Align2::LEFT_TOP, title, FontId::proportional(self.theme.set.font), pal.text);
        let plot = Rect::from_min_max(rect.left_top() + vec2(8.0, 34.0), rect.right_bottom() - vec2(8.0, 8.0));
        for i in 0..=4 {
            p.hline(plot.x_range(), plot.top() + plot.height() * i as f32 / 4.0, Stroke::new(1.0, pal.line.gamma_multiply(0.6)));
        }
        let max = max.max(1.0);
        for (n, series) in values.iter().enumerate() {
            let step = plot.width() / (HISTORY - 1) as f32;
            let skip = HISTORY - series.len();
            let points: Vec<Pos2> = series.iter().enumerate().map(|(i, v)| pos2(plot.left() + (i + skip) as f32 * step, plot.bottom() - (v / max).clamp(0.0, 1.0) * plot.height())).collect();
            p.line(points, Stroke::new(2.0, if n == 0 { pal.accent } else { pal.folder }));
        }
    }

    fn performance(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let brand = self.sys.cpus().first().map_or("", |c| c.brand());
            self.graph(ui, format!("CPU  {:.0} %   {brand}", self.sys.global_cpu_usage()), &[&self.cpu], 100.0, 170.0);
            ui.horizontal_wrapped(|ui| {
                for (i, core) in self.sys.cpus().iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(vec2(58.0, 34.0), Sense::hover());
                    ui.painter().rect_filled(r, 4.0, pal.card);
                    let used = Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * core.usage() / 100.0), r.right_bottom());
                    ui.painter().rect_filled(used, 4.0, pal.accent.gamma_multiply(0.5));
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{i} · {:.0}", core.usage()), FontId::proportional(11.0), pal.text);
                }
            });
            let ram = format!("RAM  {} / {}   swap {} / {}", human_size(self.sys.used_memory()), human_size(self.sys.total_memory()), human_size(self.sys.used_swap()), human_size(self.sys.total_swap()));
            self.graph(ui, ram, &[&self.ram], 100.0, 140.0);
            let peak = self.down.iter().chain(&self.up).fold(100_000.0f32, |a, b| a.max(*b));
            let net = format!("{}  ↓ {}/s   ↑ {}/s", self.theme.t("Network", "شبکه"), human_size(*self.down.back().unwrap_or(&0.0) as u64), human_size(*self.up.back().unwrap_or(&0.0) as u64));
            self.graph(ui, net, &[&self.down, &self.up], peak, 140.0);
            for d in self.disks.iter() {
                let (total, free) = (d.total_space(), d.available_space());
                if total == 0 {
                    continue;
                }
                let used = 1.0 - free as f32 / total as f32;
                let text = format!("{}   {} {} / {}", d.mount_point().display(), human_size(free), self.theme.t("free of", "آزاد از"), human_size(total));
                ui.add(egui::ProgressBar::new(used).fill(pal.accent.gamma_multiply(0.6)).text(text));
            }
            let up = System::uptime().unwrap_or(0);
            ui.label(format!("{}: {}d {:02}:{:02}", self.theme.t("Uptime", "روشن بوده"), up / 86400, up / 3600 % 24, up / 60 % 60));
        });
    }

    fn startup_page(&mut self, ui: &mut Ui) {
        if ui.button(self.theme.t("Manage in Windows Settings", "مدیریت در تنظیمات ویندوز")).clicked() {
            let _ = crate::sys::open("ms-settings:startupapps");
        }
        let dim = self.theme.pal.dim;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (name, command) in &self.startup {
                self.theme.label(ui, name, self.theme.pal.text);
                self.theme.label(ui, command, dim);
                ui.separator();
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.theme.follow(&ctx);
        let passed = self.last.elapsed().as_secs_f32();
        if self.every > 0.0 && passed >= self.every {
            self.last = Instant::now();
            self.refresh(passed);
        }
        ctx.request_repaint_after(Duration::from_millis(250));

        egui::Panel::top("bar").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (page, en, fa) in [(Page::Processes, "Processes", "پردازش‌ها"), (Page::Performance, "Performance", "کارایی"), (Page::Startup, "Startup", "شروع خودکار")] {
                    let title = self.theme.t(en, fa);
                    ui.selectable_value(&mut self.page, page, title);
                }
                ui.separator();
                if self.page == Page::Processes {
                    ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(self.theme.t("Search name or PID", "جست‌وجوی نام یا PID")).desired_width(200.0));
                    ui.checkbox(&mut self.grouped, self.theme.t("Group", "گروه‌بندی"));
                    let picked = self.selected.and_then(|pid| self.shown().into_iter().find(|r| r.pid == pid));
                    if ui.add_enabled(picked.is_some(), egui::Button::new(self.theme.t("End task", "پایان کار"))).clicked() {
                        if let Some(row) = picked {
                            self.confirm = Some((self.targets(&row, false), row.name));
                        }
                    }
                }
                let speed = if self.every == 0.0 { "Paused".into() } else { format!("{} s", self.every) };
                egui::ComboBox::from_id_salt("speed").selected_text(speed).width(70.0).show_ui(ui, |ui| {
                    for (v, n) in [(0.5, "0.5 s"), (1.5, "1.5 s"), (4.0, "4 s"), (0.0, "Paused")] {
                        ui.selectable_value(&mut self.every, v, n);
                    }
                });
            });
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{} {}   CPU {:.0} %   RAM {:.0} %", self.rows.len(), self.theme.t("processes", "پردازش"), self.sys.global_cpu_usage(), self.ram.back().unwrap_or(&0.0)));
                ui.colored_label(Color32::from_rgb(248, 113, 113), &self.note);
            });
        });
        egui::CentralPanel::default().show(ui, |ui| match self.page {
            Page::Processes => self.table(ui),
            Page::Performance => self.performance(ui),
            Page::Startup => self.startup_page(ui),
        });

        if let Some((pids, name)) = self.confirm.clone() {
            egui::Window::new(self.theme.t("End task?", "بسته شود؟")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
                ui.label(format!("{name} — {} {}", pids.len(), self.theme.t("process(es). Unsaved work is lost.", "پردازش. کار ذخیره‌نشده از دست می‌رود.")));
                ui.horizontal(|ui| {
                    if ui.button(self.theme.t("End", "ببند")).clicked() {
                        self.kill(&pids);
                        self.confirm = None;
                    }
                    if ui.button(self.theme.t("Cancel", "انصراف")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.confirm = None;
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping_adds_up() {
        let row = |pid: u32, name: &str| Row { pid: Pid::from_u32(pid), parent: None, name: name.into(), exe: None, cpu: 1.5, mem: 10, disk: 1, count: 1 };
        let mut g = group(&[row(9, "a"), row(5, "a"), row(7, "b")]);
        g.sort_by(|x, y| x.name.cmp(&y.name));
        assert_eq!((g[0].pid.as_u32(), g[0].count, g[0].mem, g[0].cpu), (5, 2, 20, 3.0));
        assert_eq!(g[1].count, 1);
    }
}
