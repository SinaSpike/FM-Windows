//! Task Manager: کارت‌های زنده، فهرست دسته‌بندی‌شده‌ی پردازش‌ها و پنل جزئیات.
use crate::{
    procs::{self, Counters, Info, Priority, Proc},
    shared::{self, Theme},
    text,
    theme::human_size,
};
use eframe::egui::{self, Align2, Color32, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use sysinfo::{Disks, Networks, System};

#[path = "tasks_pages.rs"]
mod pages;

pub const TITLE: &str = "FM Task Manager";
/// تعداد نقطه‌ی نمودارهای زنده
pub(crate) const HISTORY: usize = 60;
/// تاریخچه‌ی این نشست (با فاصله‌ی ۱ ثانیه، یک ساعت)
const LOG: usize = 3600;

pub(crate) const CPU: Color32 = Color32::from_rgb(56, 189, 248);
pub(crate) const MEMORY: Color32 = Color32::from_rgb(167, 139, 250);
pub(crate) const DISK: Color32 = Color32::from_rgb(251, 191, 36);
pub(crate) const NETWORK: Color32 = Color32::from_rgb(74, 222, 128);
pub(crate) const GPU: Color32 = Color32::from_rgb(244, 114, 182);
const WARN: Color32 = Color32::from_rgb(251, 146, 60);
const BAD: Color32 = Color32::from_rgb(248, 113, 113);

#[derive(Clone, Default)]
pub(crate) struct Volume {
    pub name: String,
    pub total: u64,
    pub free: u64,
}

/// یک بار نمونه‌برداری؛ در رشته‌ی جدا ساخته می‌شود تا پنجره گیر نکند.
#[derive(Clone, Default)]
pub(crate) struct Snapshot {
    pub procs: Vec<Proc>,
    pub windows: HashMap<u32, (String, bool)>,
    pub counters: Counters,
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub brand: String,
    pub frequency: u64,
    pub used: u64,
    pub total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub adapters: Vec<(String, f32, f32)>,
    pub volumes: Vec<Volume>,
}

impl Snapshot {
    pub fn down(&self) -> f32 {
        self.adapters.iter().map(|a| a.1).sum()
    }
    pub fn up(&self) -> f32 {
        self.adapters.iter().map(|a| a.2).sum()
    }
    pub fn read(&self) -> u64 {
        self.procs.iter().map(|p| p.read).sum()
    }
    pub fn write(&self) -> u64 {
        self.procs.iter().map(|p| p.write).sum()
    }
    pub fn memory_percent(&self) -> f32 {
        self.used as f32 / self.total.max(1) as f32 * 100.0
    }
}

fn sampler(every: Arc<AtomicU32>, send: mpsc::Sender<Snapshot>, ctx: egui::Context) {
    let Ok(mut sys) = System::new() else { return };
    let (Ok(mut nets), Ok(mut disks)) = (Networks::new_with_refreshed_list(), Disks::new_with_refreshed_list()) else { return };
    let (mut processes, mut pdh) = (procs::Sampler::new(), procs::Pdh::new());
    sys.refresh_cpu_all();
    let mut last: Option<Instant> = None;
    let mut round = 0u32;
    loop {
        let wait = every.load(Relaxed);
        // اولین بار و نیم ثانیه بعدش همیشه (برای داشتن اختلاف)
        let due = match last {
            None => true,
            Some(t) => wait > 0 && t.elapsed() >= Duration::from_millis(if round < 2 { 600 } else { wait as u64 }),
        };
        if !due {
            thread::sleep(Duration::from_millis(100));
            continue;
        }
        let seconds = last.map_or(1.0, |t| t.elapsed().as_secs_f32()).max(0.1);
        last = Some(Instant::now());
        round += 1;
        sys.refresh_cpu_all();
        sys.refresh_memory();
        nets.refresh(true);
        // فضای دیسک دیر عوض می‌شود
        if round % 10 == 2 {
            disks.refresh(true);
        }
        let mut list = processes.sample();
        let (counters, gpu) = pdh.sample();
        for p in &mut list {
            p.gpu = gpu.get(&p.pid).copied().unwrap_or(0.0);
        }
        let mut adapters: Vec<(String, f32, f32)> = nets.iter().map(|(name, n)| (name.to_string_lossy().into_owned(), n.received() as f32 / seconds, n.transmitted() as f32 / seconds)).collect();
        adapters.sort_by(|a, b| a.0.cmp(&b.0));
        let snapshot = Snapshot {
            windows: procs::app_windows(),
            procs: list,
            counters,
            cpu: sys.global_cpu_usage(),
            cores: sys.cpus().iter().map(|c| c.usage()).collect(),
            brand: sys.cpus().first().map_or(String::new(), |c| c.brand().trim().to_owned()),
            frequency: sys.cpus().first().map_or(0, |c| c.frequency()),
            used: sys.used_memory(),
            total: sys.total_memory(),
            swap_used: sys.used_swap(),
            swap_total: sys.total_swap(),
            adapters,
            volumes: disks.iter().filter(|d| d.total_space() > 0).map(|d| Volume { name: d.mount_point().display().to_string(), total: d.total_space(), free: d.available_space() }).collect(),
        };
        if send.send(snapshot).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Page {
    Processes,
    Performance,
    History,
    Services,
    Startup,
    Connections,
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Grouped,
    Tree,
    List,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum By {
    Name,
    Pid,
    Cpu,
    Mem,
    Read,
    Write,
    Gpu,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) enum Section {
    Apps,
    Background,
    Windows,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Pick {
    Group(Section, String),
    Pid(u32),
}

/// یک ردیف جدول
#[derive(Clone, Debug)]
pub(crate) struct Line {
    /// None یعنی سرتیتر دسته
    pick: Option<Pick>,
    section: Section,
    depth: usize,
    /// پردازش نماینده (برای نام و آیکون)
    first: usize,
    count: usize,
    pids: Vec<u32>,
    cpu: f32,
    mem: u64,
    read: u64,
    write: u64,
    gpu: f32,
    open: Option<bool>,
}

impl Line {
    fn new(procs: &[Proc], members: &[usize], section: Section, depth: usize, pick: Option<Pick>) -> Line {
        let mut line = Line { pick, section, depth, first: members.first().copied().unwrap_or(0), count: members.len(), pids: vec![], cpu: 0.0, mem: 0, read: 0, write: 0, gpu: 0.0, open: None };
        for p in members.iter().map(|&i| &procs[i]) {
            line.pids.push(p.pid);
            line.cpu += p.cpu;
            line.mem += p.mem;
            line.read += p.read;
            line.write += p.write;
            line.gpu = (line.gpu + p.gpu).min(100.0);
        }
        line
    }
}

fn section_of(p: &Proc, apps: &HashSet<String>, windows_dir: &str) -> Section {
    if apps.contains(&p.name.to_lowercase()) {
        return Section::Apps;
    }
    match &p.exe {
        Some(e) if e.to_string_lossy().to_lowercase().starts_with(windows_dir) => Section::Windows,
        None if p.pid <= 4 || procs::is_critical(&p.name) => Section::Windows,
        _ => Section::Background,
    }
}

fn order(a: &Line, b: &Line, procs: &[Proc], by: By, descending: bool) -> std::cmp::Ordering {
    let (x, y) = (&procs[a.first], &procs[b.first]);
    let o = match by {
        By::Name => x.name.to_lowercase().cmp(&y.name.to_lowercase()),
        By::Pid => x.pid.cmp(&y.pid),
        By::Cpu => a.cpu.total_cmp(&b.cpu),
        By::Mem => a.mem.cmp(&b.mem),
        By::Read => a.read.cmp(&b.read),
        By::Write => a.write.cmp(&b.write),
        By::Gpu => a.gpu.total_cmp(&b.gpu),
    };
    if descending { o.reverse() } else { o }.then(x.pid.cmp(&y.pid))
}

struct Shape<'a> {
    by: By,
    descending: bool,
    view: View,
    filter: &'a str,
    expanded: &'a HashSet<Pick>,
    closed: &'a HashSet<Section>,
    apps: &'a HashSet<String>,
    windows_dir: &'a str,
}

/// ردیف‌های جدول را از روی پردازش‌ها می‌چیند.
fn layout(procs: &[Proc], s: &Shape) -> Vec<Line> {
    let needle = s.filter.trim().to_lowercase();
    let matches = |p: &Proc| needle.is_empty() || p.name.to_lowercase().contains(&needle) || p.pid.to_string() == needle || p.exe.as_ref().is_some_and(|e| e.to_string_lossy().to_lowercase().contains(&needle));
    let shown: Vec<usize> = (0..procs.len()).filter(|&i| matches(&procs[i])).collect();
    let sort = |lines: &mut Vec<Line>| lines.sort_by(|a, b| order(a, b, procs, s.by, s.descending));
    let single = |i: usize, depth: usize| Line::new(procs, &[i], section_of(&procs[i], s.apps, s.windows_dir), depth, Some(Pick::Pid(procs[i].pid)));
    match s.view {
        View::List => {
            let mut lines: Vec<Line> = shown.iter().map(|&i| single(i, 0)).collect();
            sort(&mut lines);
            lines
        }
        View::Tree => {
            let index: HashMap<u32, usize> = shown.iter().map(|&i| (procs[i].pid, i)).collect();
            let mut children: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
            for &i in &shown {
                // شماره‌ی والد ممکن است به پردازش تازه‌تری رسیده باشد
                let parent = index.get(&procs[i].parent).copied().filter(|&j| j != i && procs[j].started <= procs[i].started && procs[i].parent != 0);
                children.entry(parent).or_default().push(i);
            }
            let mut out = vec![];
            let mut visited = HashSet::new();
            let mut stack: Vec<(Option<usize>, usize, usize)> = vec![];
            let push = |stack: &mut Vec<(Option<usize>, usize, usize)>, parent: Option<usize>, depth: usize| {
                let mut lines: Vec<Line> = children.get(&parent).into_iter().flatten().map(|&i| single(i, depth)).collect();
                sort(&mut lines);
                stack.extend(lines.iter().rev().map(|l| (parent, l.first, depth)));
            };
            push(&mut stack, None, 0);
            while let Some((_, i, depth)) = stack.pop() {
                if !visited.insert(i) {
                    continue;
                }
                let mut line = single(i, depth);
                // در درخت، کلید باز/بسته یعنی «بسته شده»
                let has = children.contains_key(&Some(i));
                let closed = s.expanded.contains(&Pick::Pid(procs[i].pid));
                line.open = has.then_some(!closed);
                out.push(line);
                if has && !closed {
                    push(&mut stack, Some(i), depth + 1);
                }
            }
            out
        }
        View::Grouped => {
            let mut groups: HashMap<(Section, String), Vec<usize>> = HashMap::new();
            for &i in &shown {
                groups.entry((section_of(&procs[i], s.apps, s.windows_dir), procs[i].name.to_lowercase())).or_default().push(i);
            }
            let mut out = vec![];
            for section in [Section::Apps, Section::Background, Section::Windows] {
                let mine: Vec<(&String, &Vec<usize>)> = groups.iter().filter(|(k, _)| k.0 == section).map(|(k, v)| (&k.1, v)).collect();
                if mine.is_empty() {
                    continue;
                }
                let all: Vec<usize> = mine.iter().flat_map(|(_, v)| v.iter().copied()).collect();
                let mut head = Line::new(procs, &all, section, 0, None);
                head.open = Some(!s.closed.contains(&section));
                let open = head.open == Some(true);
                out.push(head);
                if !open {
                    continue;
                }
                let mut lines: Vec<Line> = mine
                    .iter()
                    .map(|(name, members)| {
                        let mut members = (*members).clone();
                        members.sort_by_key(|&i| procs[i].pid);
                        let pick = if members.len() == 1 { Pick::Pid(procs[members[0]].pid) } else { Pick::Group(section, (*name).clone()) };
                        let mut line = Line::new(procs, &members, section, 0, Some(pick.clone()));
                        line.open = (members.len() > 1).then(|| s.expanded.contains(&pick));
                        line
                    })
                    .collect();
                sort(&mut lines);
                for line in lines {
                    let open = line.open == Some(true);
                    let pids = line.pids.clone();
                    out.push(line);
                    if open {
                        let mut inner: Vec<Line> = shown.iter().filter(|&&i| pids.contains(&procs[i].pid)).map(|&i| single(i, 1)).collect();
                        sort(&mut inner);
                        out.extend(inner);
                    }
                }
            }
            out
        }
    }
}

/// متنی که فارسی را هم درست می‌چیند، روی نقاش
pub(crate) fn write(p: &egui::Painter, pos: Pos2, align: Align2, s: &str, size: f32, color: Color32) -> Rect {
    let galley = p.layout_job(text::job(s, size, color));
    let rect = align.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
    rect
}

/// نمودار خطی با سایه‌ی زیرش
pub(crate) fn spark(p: &egui::Painter, rect: Rect, values: &VecDeque<f32>, max: f32, color: Color32, fill: bool) {
    if values.len() < 2 {
        return;
    }
    let step = rect.width() / (HISTORY - 1) as f32;
    let skip = HISTORY.saturating_sub(values.len());
    let points: Vec<Pos2> = values.iter().enumerate().map(|(i, v)| pos2(rect.left() + (i + skip) as f32 * step, rect.bottom() - (v / max.max(0.001)).clamp(0.0, 1.0) * rect.height())).collect();
    if fill {
        let mut mesh = egui::Mesh::default();
        for (i, point) in points.iter().enumerate() {
            mesh.colored_vertex(*point, color.gamma_multiply(0.28));
            mesh.colored_vertex(pos2(point.x, rect.bottom()), color.gamma_multiply(0.02));
            if i > 0 {
                let n = i as u32 * 2;
                mesh.add_triangle(n - 2, n - 1, n);
                mesh.add_triangle(n - 1, n + 1, n);
            }
        }
        p.add(egui::Shape::mesh(mesh));
    }
    p.line(points, Stroke::new(1.6, color));
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    q.push_back(v);
    while q.len() > HISTORY {
        q.pop_front();
    }
}

pub(crate) fn rate(bytes: f32) -> String {
    format!("{}/s", human_size(bytes.max(0.0) as u64))
}

#[derive(Default)]
pub(crate) struct Series {
    pub cpu: VecDeque<f32>,
    pub cores: Vec<VecDeque<f32>>,
    pub memory: VecDeque<f32>,
    pub read: VecDeque<f32>,
    pub write: VecDeque<f32>,
    pub down: VecDeque<f32>,
    pub up: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
}

impl Series {
    fn add(&mut self, s: &Snapshot) {
        push(&mut self.cpu, s.cpu);
        self.cores.resize_with(s.cores.len(), VecDeque::new);
        for (q, v) in self.cores.iter_mut().zip(&s.cores) {
            push(q, *v);
        }
        push(&mut self.memory, s.memory_percent());
        push(&mut self.read, s.read() as f32);
        push(&mut self.write, s.write() as f32);
        push(&mut self.down, s.down());
        push(&mut self.up, s.up());
        push(&mut self.gpu, s.counters.gpu.unwrap_or(0.0));
    }
}

/// یک لحظه از تاریخچه
pub(crate) struct Moment {
    pub at: chrono::DateTime<chrono::Local>,
    /// cpu، حافظه (درصد)، دیسک و شبکه (بایت بر ثانیه)، gpu
    pub values: [f32; 5],
    pub top_cpu: Vec<(String, f32)>,
    pub top_memory: Vec<(String, u64)>,
    pub top_disk: Vec<(String, u64)>,
}

impl Moment {
    fn of(s: &Snapshot) -> Moment {
        let mut names: HashMap<&str, (f32, u64, u64)> = HashMap::new();
        for p in &s.procs {
            let e = names.entry(&p.name).or_default();
            *e = (e.0 + p.cpu, e.1 + p.mem, e.2 + p.read + p.write);
        }
        let top = |key: fn(&(f32, u64, u64)) -> f64| {
            let mut list: Vec<(&&str, &(f32, u64, u64))> = names.iter().collect();
            list.sort_by(|a, b| key(b.1).total_cmp(&key(a.1)));
            list.into_iter().take(8).filter(|(_, v)| key(v) > 0.0).map(|(n, v)| (n.to_string(), *v)).collect::<Vec<_>>()
        };
        Moment {
            at: chrono::Local::now(),
            values: [s.cpu, s.memory_percent(), (s.read() + s.write()) as f32, s.down() + s.up(), s.counters.gpu.unwrap_or(0.0)],
            top_cpu: top(|v| v.0 as f64).into_iter().map(|(n, v)| (n, v.0)).collect(),
            top_memory: top(|v| v.1 as f64).into_iter().map(|(n, v)| (n, v.1)).collect(),
            top_disk: top(|v| v.2 as f64).into_iter().map(|(n, v)| (n, v.2)).collect(),
        }
    }
}

enum Act {
    End(Vec<u32>),
    Suspend(Vec<u32>, bool),
    Priority(Vec<u32>, Priority),
    Efficiency(Vec<u32>, bool),
    Ask(Vec<u32>, String),
}

pub(crate) struct App {
    pub theme: Theme,
    pub now: Snapshot,
    pub series: Series,
    pub log: VecDeque<Moment>,
    receive: mpsc::Receiver<Snapshot>,
    every: Arc<AtomicU32>,
    speed: u32,
    pub page: Page,
    view: View,
    pub by: By,
    pub descending: bool,
    pub filter: String,
    selected: Option<Pick>,
    expanded: HashSet<Pick>,
    closed: HashSet<Section>,
    details: bool,
    confirm: Option<(Vec<u32>, String)>,
    pub note: String,
    noted: Instant,
    icons: HashMap<PathBuf, Option<egui::TextureHandle>>,
    info: HashMap<PathBuf, Info>,
    /// سهمیه‌ی خواندن آیکون در هر فریم
    budget: u8,
    follow: (VecDeque<f32>, VecDeque<f32>),
    windows_dir: String,
    pub pages: pages::State,
}

pub fn run() -> eframe::Result {
    shared::run(TITLE, [1220.0, 780.0], |ctx| {
        let (send, receive) = mpsc::channel();
        let every = Arc::new(AtomicU32::new(1000));
        let (timer, repaint) = (every.clone(), ctx.clone());
        thread::spawn(move || sampler(timer, send, repaint));
        let windows_dir = std::env::var("WINDIR").map_or_else(|_| r"c:\windows\".into(), |w| format!("{}\\", w.to_lowercase()));
        Box::new(App {
            theme: Theme::new(ctx),
            now: Snapshot::default(),
            series: Series::default(),
            log: VecDeque::new(),
            receive,
            every,
            speed: 1000,
            page: Page::Processes,
            view: View::Grouped,
            by: By::Cpu,
            descending: true,
            filter: String::new(),
            selected: None,
            expanded: HashSet::new(),
            closed: HashSet::new(),
            details: true,
            confirm: None,
            note: String::new(),
            noted: Instant::now(),
            icons: HashMap::new(),
            info: HashMap::new(),
            budget: 0,
            follow: Default::default(),
            windows_dir,
            pages: pages::State::default(),
        })
    })
}

impl App {
    pub fn say(&mut self, message: String) {
        self.note = message;
        self.noted = Instant::now();
    }

    fn pause_for_keys(&self, ctx: &egui::Context) {
        // نگه داشتن Ctrl فهرست را ثابت می‌کند تا بشود روی ردیف کلیک کرد
        let held = ctx.input(|i| i.modifiers.ctrl) && matches!(self.page, Page::Processes);
        self.every.store(if held { 0 } else { self.speed }, Relaxed);
    }

    fn take(&mut self) {
        while let Ok(s) = self.receive.try_recv() {
            self.series.add(&s);
            self.log.push_back(Moment::of(&s));
            while self.log.len() > LOG {
                self.log.pop_front();
            }
            self.now = s;
            let pids = self.picked_pids();
            if !pids.is_empty() {
                let mine = self.now.procs.iter().filter(|p| pids.contains(&p.pid));
                let (cpu, mem) = mine.fold((0.0, 0u64), |a, p| (a.0 + p.cpu, a.1 + p.mem));
                push(&mut self.follow.0, cpu);
                push(&mut self.follow.1, mem as f32);
            }
        }
    }

    fn picked_pids(&self) -> Vec<u32> {
        match &self.selected {
            Some(Pick::Pid(pid)) => self.now.procs.iter().filter(|p| p.pid == *pid).map(|p| p.pid).collect(),
            Some(Pick::Group(section, name)) => {
                let apps = self.app_names();
                self.now.procs.iter().filter(|p| p.name.to_lowercase() == *name && section_of(p, &apps, &self.windows_dir) == *section).map(|p| p.pid).collect()
            }
            None => vec![],
        }
    }

    fn app_names(&self) -> HashSet<String> {
        self.now.procs.iter().filter(|p| self.now.windows.contains_key(&p.pid)).map(|p| p.name.to_lowercase()).collect()
    }

    fn info(&mut self, path: &PathBuf) -> Info {
        if let Some(i) = self.info.get(path) {
            return i.clone();
        }
        if self.budget == 0 {
            return Info::default();
        }
        self.budget -= 1;
        let info = procs::file_info(path);
        self.info.insert(path.clone(), info.clone());
        info
    }

    pub fn icon(&mut self, ui: &Ui, rect: Rect, exe: Option<&PathBuf>) {
        let texture = exe.and_then(|path| {
            if !self.icons.contains_key(path) {
                if self.budget == 0 {
                    ui.ctx().request_repaint();
                    return None;
                }
                self.budget -= 1;
                let loaded = crate::win::icon(path).map(|image| ui.ctx().load_texture(path.to_string_lossy(), image, egui::TextureOptions::LINEAR));
                self.icons.insert(path.clone(), loaded);
            }
            self.icons[path].clone()
        });
        match texture {
            Some(t) => {
                ui.painter().image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let dim = self.theme.pal.dim;
                ui.painter().rect_stroke(rect.shrink(1.5), 3.0, Stroke::new(1.2, dim), StrokeKind::Inside);
                ui.painter().hline(rect.shrink(1.5).x_range(), rect.top() + 5.0, Stroke::new(1.2, dim));
            }
        }
    }

    /// نام خوانای برنامه
    fn title(&mut self, p: &Proc) -> String {
        let description = p.exe.as_ref().map(|e| self.info(e).description).unwrap_or_default();
        if description.is_empty() { p.name.trim_end_matches(".exe").to_owned() } else { description }
    }

    fn run_act(&mut self, act: Act) {
        let name = |pid: u32| self.now.procs.iter().find(|p| p.pid == pid).map_or(String::new(), |p| p.name.clone());
        let own = std::process::id();
        // هیچ‌وقت خودمان یا پردازش حیاتی ویندوز
        let safe = |pids: Vec<u32>| -> Vec<u32> { pids.into_iter().filter(|&p| p > 4 && p != own && !procs::is_critical(&name(p))).collect() };
        let (results, asked): (Vec<Result<(), String>>, usize) = match act {
            Act::Ask(pids, title) => {
                let allowed = safe(pids);
                if allowed.is_empty() {
                    let message = self.theme.t("This is a critical Windows process; ending it would crash Windows.", "این پردازش حیاتی ویندوز است؛ بستنش ویندوز را از کار می‌اندازد.").to_owned();
                    self.say(message);
                } else {
                    self.confirm = Some((allowed, title));
                }
                return;
            }
            Act::End(pids) => {
                let pids = safe(pids);
                (pids.iter().map(|&p| procs::terminate(p)).collect(), pids.len())
            }
            Act::Suspend(pids, on) => {
                let pids = safe(pids);
                (pids.iter().map(|&p| procs::suspend(p, on)).collect(), pids.len())
            }
            Act::Priority(pids, level) => {
                let pids = safe(pids);
                (pids.iter().map(|&p| procs::set_priority(p, level)).collect(), pids.len())
            }
            Act::Efficiency(pids, on) => {
                let pids = safe(pids);
                (pids.iter().map(|&p| procs::efficiency(p, on)).collect(), pids.len())
            }
        };
        let errors: Vec<&String> = results.iter().filter_map(|r| r.as_ref().err()).collect();
        let message = match errors.first() {
            Some(e) => format!("{} / {asked}: {e}", errors.len()),
            None if asked == 0 => self.theme.t("Nothing to do (protected process)", "کاری انجام نشد (پردازش محافظت‌شده)").to_owned(),
            None => self.theme.t("Done", "انجام شد").to_owned(),
        };
        self.say(message);
    }

    fn header(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let size = self.theme.set.font;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let pages = [(Page::Processes, "Processes", "پردازش‌ها"), (Page::Performance, "Performance", "کارایی"), (Page::History, "History", "تاریخچه"), (Page::Services, "Services", "سرویس‌ها"), (Page::Startup, "Startup", "شروع خودکار"), (Page::Connections, "Connections", "اتصال‌ها")];
            for (page, en, fa) in pages {
                let title = self.theme.t(en, fa);
                let job = text::job(title, size + 0.5, if self.page == page { pal.text } else { pal.dim });
                let galley = ui.painter().layout_job(job);
                let (r, response) = ui.allocate_exact_size(vec2(galley.size().x + 18.0, 32.0), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(r.shrink(2.0), 7.0, pal.hover);
                }
                ui.painter().galley(r.center() - galley.size() / 2.0, galley, pal.text);
                if self.page == page {
                    ui.painter().rect_filled(Rect::from_center_size(pos2(r.center().x, r.bottom() - 2.0), vec2(22.0, 3.0)), 2.0, pal.accent);
                }
                if response.clicked() {
                    self.open(page);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.page == Page::Processes {
                    if ui.selectable_label(self.details, self.theme.t("Details", "جزئیات")).clicked() {
                        self.details = !self.details;
                    }
                    for (view, en, fa) in [(View::List, "List", "فهرست"), (View::Tree, "Tree", "درخت"), (View::Grouped, "Groups", "دسته‌ای")] {
                        let title = self.theme.t(en, fa);
                        if ui.selectable_label(self.view == view, title).clicked() && self.view != view {
                            self.view = view;
                            self.expanded.clear();
                        }
                    }
                    ui.separator();
                }
                let hint = self.theme.t("Search name, PID or path   (Ctrl+F)", "جست‌وجوی نام، PID یا مسیر   (Ctrl+F)");
                let width = (ui.available_width() - 8.0).clamp(80.0, 300.0);
                let field = ui.add(egui::TextEdit::singleline(&mut self.filter).id(egui::Id::unique("task-search")).hint_text(hint).desired_width(width));
                if ui.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
                    field.request_focus();
                }
            });
        });
        ui.add_space(2.0);
    }

    pub fn open(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.pages.enter(page);
        }
    }

    fn cards(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let s = &self.now;
        let freq = s.frequency as f32 * s.counters.performance.unwrap_or(100.0) / 100.0;
        let disk = (s.read() + s.write()) as f32;
        let net = s.down() + s.up();
        let peak = |a: &VecDeque<f32>, b: &VecDeque<f32>| a.iter().zip(b).map(|(x, y)| x + y).fold(1_000_000.0, f32::max);
        let sum = |a: &VecDeque<f32>, b: &VecDeque<f32>| a.iter().zip(b).map(|(x, y)| x + y).collect::<VecDeque<f32>>();
        let t = |en: &'static str, fa: &'static str| if self.theme.set.persian { fa } else { en };
        let mut cards = vec![
            (t("CPU", "پردازنده"), CPU, format!("{:.0}", s.cpu), "%".to_owned(), if freq > 0.0 { format!("{:.2} GHz", freq / 1000.0) } else { String::new() }, self.series.cpu.clone(), 100.0),
            (t("Memory", "حافظه"), MEMORY, format!("{:.1}", s.used as f64 / 1073741824.0), format!("/ {:.1} GB", s.total as f64 / 1073741824.0), format!("{:.0} %", s.memory_percent()), self.series.memory.clone(), 100.0),
            (
                t("Disk", "دیسک"),
                DISK,
                human_size(disk as u64).split(' ').next().unwrap_or("0").to_owned(),
                format!("{}/s", human_size(disk as u64).split(' ').nth(1).unwrap_or("B")),
                s.counters.disk_active.map_or(String::new(), |a| format!("{} {a:.0} %", t("Active", "فعالیت"))),
                sum(&self.series.read, &self.series.write),
                peak(&self.series.read, &self.series.write),
            ),
            (
                t("Network", "شبکه"),
                NETWORK,
                human_size(net as u64).split(' ').next().unwrap_or("0").to_owned(),
                format!("{}/s", human_size(net as u64).split(' ').nth(1).unwrap_or("B")),
                format!("↓ {}   ↑ {}", rate(s.down()), rate(s.up())),
                sum(&self.series.down, &self.series.up),
                peak(&self.series.down, &self.series.up),
            ),
        ];
        if let Some(gpu) = s.counters.gpu {
            cards.push(("GPU", GPU, format!("{gpu:.0}"), "%".to_owned(), s.counters.gpu_memory.map_or(String::new(), human_size), self.series.gpu.clone(), 100.0));
        }
        let width = ui.available_width();
        let (strip, _) = ui.allocate_exact_size(vec2(width, 104.0), Sense::hover());
        let each = (width - 8.0 * (cards.len() - 1) as f32) / cards.len() as f32;
        let mut jump = None;
        for (n, (name, color, value, unit, sub, history, max)) in cards.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(strip.left() + n as f32 * (each + 8.0), strip.top()), vec2(each, strip.height()));
            let response = ui.interact(r, ui.scope_id().with(("card", n)), Sense::click());
            let p = ui.painter().with_clip_rect(r);
            p.rect_filled(r, 12.0, pal.card);
            spark(&p, Rect::from_min_max(pos2(r.left() + 1.0, r.top() + 44.0), pos2(r.right() - 1.0, r.bottom() - 2.0)), &history, max, color, true);
            p.circle_filled(r.left_top() + vec2(16.0, 16.0), 4.0, color);
            write(&p, r.left_top() + vec2(26.0, 16.0), Align2::LEFT_CENTER, name, 12.5, pal.dim);
            let big = write(&p, r.left_top() + vec2(13.0, 46.0), Align2::LEFT_CENTER, &value, 30.0, pal.text);
            write(&p, pos2(big.right() + 5.0, big.bottom() - 5.0), Align2::LEFT_BOTTOM, &unit, 13.0, pal.dim);
            write(&p, r.left_top() + vec2(15.0, 76.0), Align2::LEFT_CENTER, &sub, 11.5, pal.dim);
            p.rect_stroke(r, 12.0, Stroke::new(1.0, if response.hovered() { color.gamma_multiply(0.7) } else { pal.line }), StrokeKind::Inside);
            if response.clicked() {
                jump = Some(n);
            }
        }
        if let Some(n) = jump {
            self.pages.resource = n;
            self.open(Page::Performance);
        }
    }

    fn table(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let size = self.theme.set.font;
        let h = self.theme.set.row.clamp(28.0, 44.0);
        let apps = self.app_names();
        let lines = layout(
            &self.now.procs,
            &Shape { by: self.by, descending: self.descending, view: self.view, filter: &self.filter, expanded: &self.expanded, closed: &self.closed, apps: &apps, windows_dir: &self.windows_dir },
        );
        let width = ui.available_width() - 12.0;
        let s = &self.now;
        let mut columns: Vec<(By, &str, f32, String)> = vec![
            (By::Pid, "PID", 66.0, String::new()),
            (By::Cpu, "CPU", 70.0, format!("{:.0}%", s.cpu)),
            (By::Mem, self.theme.t("Memory", "حافظه"), 92.0, format!("{:.0}%", s.memory_percent())),
            (By::Read, self.theme.t("Disk read", "خواندن"), 92.0, rate(s.read() as f32)),
            (By::Write, self.theme.t("Disk write", "نوشتن"), 92.0, rate(s.write() as f32)),
        ];
        if let Some(gpu) = s.counters.gpu {
            columns.push((By::Gpu, "GPU", 64.0, format!("{gpu:.0}%")));
        }
        // پنجره‌ی باریک: ستون‌های کم‌اهمیت حذف می‌شوند
        for drop in [By::Write, By::Read, By::Pid] {
            if width - columns.iter().map(|c| c.2).sum::<f32>() < 250.0 {
                columns.retain(|c| c.0 != drop);
            }
        }
        let name_width = width - columns.iter().map(|c| c.2).sum::<f32>();

        let (head, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
        let mut x = head.left();
        let processes = format!("{} {}", s.procs.len(), self.theme.t("processes", "پردازش"));
        let name_title = self.theme.t("Name", "نام");
        for (by, title, w, total) in std::iter::once((By::Name, name_title, name_width, processes)).chain(columns.iter().map(|c| (c.0, c.1, c.2, c.3.clone()))) {
            let r = Rect::from_min_size(pos2(x, head.top()), vec2(w, head.height()));
            let response = ui.interact(r, ui.scope_id().with(("column", title)), Sense::click());
            if response.clicked() {
                if self.by == by {
                    self.descending = !self.descending;
                } else {
                    (self.by, self.descending) = (by, !matches!(by, By::Name | By::Pid));
                }
            }
            let p = ui.painter().with_clip_rect(r);
            if response.hovered() {
                p.rect_filled(r, 6.0, pal.hover);
            }
            let (align, at) = if by == By::Name { (Align2::LEFT_CENTER, r.left() + 10.0) } else { (Align2::RIGHT_CENTER, r.right() - 8.0) };
            write(&p, pos2(at, r.top() + 14.0), align, &total, size + 2.0, pal.text);
            let label = write(&p, pos2(at, r.top() + 32.0), align, title, size - 2.0, if self.by == by { pal.accent } else { pal.dim });
            if self.by == by {
                let c = pos2(if by == By::Name { label.right() + 8.0 } else { label.left() - 8.0 }, label.center().y);
                let d = if self.descending { 2.5 } else { -2.5 };
                p.line(vec![c + vec2(-3.5, -d), c + vec2(0.0, d), c + vec2(3.5, -d)], Stroke::new(1.4, pal.accent));
            }
            x += w;
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, pal.line));

        let mut act = None;
        let total_memory = self.now.total.max(1) as f32;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, lines.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in &lines[range] {
                let (rect, response) = ui.allocate_exact_size(vec2(width, h), Sense::click());
                let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                let proc = self.now.procs[line.first].clone();
                let header = line.pick.is_none();
                let section_color = match line.section {
                    Section::Apps => CPU,
                    Section::Background => GPU,
                    Section::Windows => Color32::from_rgb(148, 163, 184),
                };
                if header {
                    p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 6.0, section_color.gamma_multiply(0.1));
                } else if line.pick == self.selected {
                    p.rect_filled(rect, 6.0, pal.accent.gamma_multiply(0.28));
                } else if response.hovered() {
                    p.rect_filled(rect, 6.0, pal.hover);
                }
                let mut left = rect.left() + 6.0 + line.depth as f32 * 18.0;
                // فلش باز و بسته
                let arrow = Rect::from_min_size(pos2(left, rect.top()), vec2(18.0, h));
                let mut toggled = false;
                if let Some(open) = line.open {
                    let c = arrow.center();
                    let points = if open { vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.5), c + vec2(4.0, -2.0)] } else { vec![c + vec2(-2.0, -4.0), c + vec2(2.5, 0.0), c + vec2(-2.0, 4.0)] };
                    p.line(points, Stroke::new(1.4, pal.dim));
                    let on_arrow = response.interact_pointer_pos().is_some_and(|at| arrow.expand2(vec2(3.0, 0.0)).contains(at));
                    toggled = response.clicked() && (on_arrow || header) || response.double_clicked();
                }
                left += 20.0;
                let mid = rect.center().y;
                let name_area = p.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.left() + name_width, rect.bottom())).intersect(p.clip_rect()));
                if header {
                    let title = match line.section {
                        Section::Apps => self.theme.t("Apps", "برنامه‌ها"),
                        Section::Background => self.theme.t("Background processes", "پردازش‌های پس‌زمینه"),
                        Section::Windows => self.theme.t("Windows processes", "پردازش‌های ویندوز"),
                    };
                    p.rect_filled(Rect::from_center_size(pos2(left + 5.0, mid), vec2(9.0, 9.0)), 2.0, section_color);
                    let r = write(&name_area, pos2(left + 18.0, mid), Align2::LEFT_CENTER, title, size + 0.5, pal.text);
                    badge(&name_area, pos2(r.right() + 10.0, mid), &line.count.to_string(), section_color);
                } else {
                    self.icon(ui, Rect::from_center_size(pos2(left + 9.0, mid), vec2(18.0, 18.0)), proc.exe.as_ref());
                    left += 26.0;
                    let title = if line.depth > 0 && self.view == View::Grouped {
                        self.now.windows.get(&proc.pid).map_or_else(|| proc.name.clone(), |w| w.0.clone())
                    } else {
                        self.title(&proc)
                    };
                    let r = write(&name_area, pos2(left, mid), Align2::LEFT_CENTER, &title, size, pal.text);
                    let mut after = r.right() + 8.0;
                    if line.count > 1 {
                        after = badge(&name_area, pos2(after, mid), &line.count.to_string(), pal.dim) + 6.0;
                    }
                    after = write(&name_area, pos2(after, mid), Align2::LEFT_CENTER, &proc.name, size - 2.0, pal.dim).right() + 8.0;
                    if line.pids.iter().any(|pid| self.now.windows.get(pid).is_some_and(|w| w.1)) {
                        after = badge(&name_area, pos2(after, mid), self.theme.t("Not responding", "پاسخ نمی‌دهد"), WARN) + 6.0;
                    }
                    if line.count == 1 && proc.suspended {
                        badge(&name_area, pos2(after, mid), self.theme.t("Suspended", "معلق"), CPU);
                    }
                }
                let mut x = rect.left() + name_width;
                for (by, _, w, _) in &columns {
                    let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, h));
                    let (value, heat) = match by {
                        By::Pid => (if line.count == 1 && !header { proc.pid.to_string() } else { String::new() }, 0.0),
                        By::Cpu => (format!("{:.1}%", line.cpu), line.cpu / 30.0),
                        By::Mem => (human_size(line.mem), line.mem as f32 / total_memory * 7.0),
                        By::Read => (if line.read == 0 { "0".into() } else { rate(line.read as f32) }, line.read as f32 / 30e6),
                        By::Write => (if line.write == 0 { "0".into() } else { rate(line.write as f32) }, line.write as f32 / 30e6),
                        By::Gpu => (format!("{:.1}%", line.gpu), line.gpu / 40.0),
                        By::Name => (String::new(), 0.0),
                    };
                    let idle = value == "0" || value == "0.0%";
                    if !header && heat > 0.03 && !idle {
                        p.rect_filled(cell.shrink2(vec2(2.0, 2.0)), 5.0, DISK.gamma_multiply((heat.min(1.0) * 0.4).max(0.07)));
                    }
                    let color = if idle || header || *by == By::Pid { pal.dim } else { pal.text };
                    write(&p, pos2(cell.right() - 8.0, mid), Align2::RIGHT_CENTER, &value, size - 0.5, color);
                    x += w;
                }

                if toggled {
                    match &line.pick {
                        None => {
                            if !self.closed.remove(&line.section) {
                                self.closed.insert(line.section);
                            }
                        }
                        Some(pick) => {
                            if !self.expanded.remove(pick) {
                                self.expanded.insert(pick.clone());
                            }
                        }
                    }
                }
                if !header && (response.clicked() || response.secondary_clicked()) && !toggled && self.selected != line.pick {
                    self.selected = line.pick.clone();
                    self.follow = Default::default();
                }
                if !header {
                    let title = self.title(&proc);
                    let pids = line.pids.clone();
                    response.context_menu(|ui| {
                        if let Some(a) = self.menu(ui, &proc, &pids, &title) {
                            act = Some(a);
                        }
                    });
                }
            }
        });
        if let Some(a) = act {
            self.run_act(a);
        }
    }

    fn tree_of(&self, roots: &[u32]) -> Vec<u32> {
        let mut out = roots.to_vec();
        let mut i = 0;
        while i < out.len() {
            let parent = self.now.procs.iter().find(|p| p.pid == out[i]).map_or(0, |p| p.started);
            for p in &self.now.procs {
                if p.parent == out[i] && p.started >= parent && !out.contains(&p.pid) {
                    out.push(p.pid);
                }
            }
            i += 1;
        }
        out
    }

    fn menu(&mut self, ui: &mut Ui, proc: &Proc, pids: &[u32], title: &str) -> Option<Act> {
        let mut act = None;
        ui.set_min_width(220.0);
        if ui.button(self.theme.t("End task                                  Del", "پایان کار                                  Del")).clicked() {
            act = Some(Act::Ask(pids.to_vec(), title.to_owned()));
        }
        if ui.button(self.theme.t("End process tree", "پایان با زیرمجموعه‌ها")).clicked() {
            act = Some(Act::Ask(self.tree_of(pids), title.to_owned()));
        }
        let suspended = proc.suspended;
        if ui.button(if suspended { self.theme.t("Resume", "ادامه") } else { self.theme.t("Suspend", "معلق کردن") }).clicked() {
            act = Some(Act::Suspend(pids.to_vec(), !suspended));
        }
        ui.separator();
        ui.menu_button(self.theme.t("Priority", "اولویت"), |ui| {
            for (level, en, fa) in [(Priority::High, "High", "زیاد"), (Priority::AboveNormal, "Above normal", "بالاتر از معمول"), (Priority::Normal, "Normal", "معمول"), (Priority::BelowNormal, "Below normal", "پایین‌تر از معمول"), (Priority::Idle, "Low", "کم")] {
                if ui.button(self.theme.t(en, fa)).clicked() {
                    act = Some(Act::Priority(pids.to_vec(), level));
                    ui.close();
                }
            }
        });
        if ui.button(self.theme.t("Efficiency mode on", "روشن کردن حالت کم‌مصرف")).clicked() {
            act = Some(Act::Efficiency(pids.to_vec(), true));
        }
        if ui.button(self.theme.t("Efficiency mode off", "خاموش کردن حالت کم‌مصرف")).clicked() {
            act = Some(Act::Efficiency(pids.to_vec(), false));
        }
        ui.separator();
        if let Some(exe) = &proc.exe {
            if ui.button(self.theme.t("Open file location", "باز کردن پوشه‌ی برنامه")).clicked() {
                if let Some(dir) = exe.parent() {
                    let _ = shared::launch(&[&dir.to_string_lossy()]);
                }
                ui.close();
            }
            if ui.button(self.theme.t("Properties", "مشخصات")).clicked() {
                procs::properties(exe);
                ui.close();
            }
            if ui.button(self.theme.t("Copy path", "کپی مسیر")).clicked() {
                ui.ctx().copy_text(exe.display().to_string());
                ui.close();
            }
        }
        if ui.button(self.theme.t("Search online", "جست‌وجو در اینترنت")).clicked() {
            let query: String = proc.name.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).collect();
            let _ = crate::sys::open(format!("https://www.google.com/search?q={query}+process"));
            ui.close();
        }
        if act.is_some() {
            ui.close();
        }
        act
    }

    fn side(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let pids = self.picked_pids();
        let proc = pids.first().and_then(|pid| self.now.procs.iter().find(|p| p.pid == *pid)).cloned();
        let mut act = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.add_space(6.0);
            let Some(proc) = proc else {
                self.this_pc(ui);
                return;
            };
            let info = proc.exe.as_ref().map(|e| self.info(e)).unwrap_or_default();
            let title = self.title(&proc);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                self.icon(ui, r, proc.exe.as_ref());
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(text::job(&title, 17.0, pal.text)).truncate());
                    let many = if pids.len() > 1 { format!("{} · {} {}", proc.name, pids.len(), self.theme.t("processes", "پردازش")) } else { proc.name.clone() };
                    ui.add(egui::Label::new(text::job(&many, 12.0, pal.dim)).truncate());
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(egui::RichText::new(self.theme.t("End task", "پایان کار")).color(BAD)).clicked() {
                    act = Some(Act::Ask(pids.clone(), title.clone()));
                }
                let label = if proc.suspended { self.theme.t("Resume", "ادامه") } else { self.theme.t("Suspend", "معلق") };
                if ui.button(label).clicked() {
                    act = Some(Act::Suspend(pids.clone(), !proc.suspended));
                }
                if ui.button(self.theme.t("Efficiency", "کم‌مصرف")).clicked() {
                    act = Some(Act::Efficiency(pids.clone(), true));
                }
                if let Some(exe) = &proc.exe {
                    if ui.button(self.theme.t("Folder", "پوشه")).clicked() {
                        if let Some(dir) = exe.parent() {
                            let _ = shared::launch(&[&dir.to_string_lossy()]);
                        }
                    }
                }
            });
            ui.add_space(8.0);
            let (cpu, mem) = (self.follow.0.back().copied().unwrap_or(0.0), self.follow.1.back().copied().unwrap_or(0.0));
            let top = self.follow.1.iter().fold(1.0f32, |a, b| a.max(*b)) * 1.25;
            let cpu_top = self.follow.0.iter().fold(5.0f32, |a, b| a.max(*b)) * 1.2;
            for (name, value, history, max, color) in [("CPU", format!("{cpu:.1} %"), &self.follow.0, cpu_top, CPU), (self.theme.t("Memory", "حافظه"), human_size(mem as u64), &self.follow.1, top, MEMORY)] {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                p.rect_filled(r, 10.0, pal.card);
                spark(&p, Rect::from_min_max(r.min + vec2(1.0, 24.0), r.max - vec2(1.0, 2.0)), history, max, color, true);
                write(&p, r.left_top() + vec2(10.0, 13.0), Align2::LEFT_CENTER, name, 12.0, pal.dim);
                write(&p, r.right_top() + vec2(-10.0, 13.0), Align2::RIGHT_CENTER, &value, 13.0, pal.text);
                ui.add_space(2.0);
            }
            ui.add_space(6.0);
            let (threads, handles) = self.now.procs.iter().filter(|p| pids.contains(&p.pid)).fold((0, 0), |a, p| (a.0 + p.threads, a.1 + p.handles));
            let mut rows: Vec<(&str, String)> = vec![];
            if pids.len() == 1 {
                rows.push(("PID", proc.pid.to_string()));
                if let Some(parent) = self.now.procs.iter().find(|p| p.pid == proc.parent) {
                    rows.push((self.theme.t("Parent", "والد"), format!("{} ({})", parent.name, parent.pid)));
                }
            }
            rows.push((self.theme.t("Threads", "رشته‌ها"), threads.to_string()));
            if handles > 0 {
                rows.push(("Handles", handles.to_string()));
            }
            // FILETIME از سال ۱۶۰۱ شروع می‌شود
            if proc.started > 116_444_736_000_000_000 {
                let unix = (proc.started - 116_444_736_000_000_000) / 10_000_000;
                let when = std::time::UNIX_EPOCH + Duration::from_secs(unix);
                rows.push((self.theme.t("Started", "شروع"), crate::theme::date(Some(when), self.theme.set.jalali)));
            }
            rows.push((self.theme.t("Publisher", "سازنده"), info.company.clone()));
            rows.push((self.theme.t("Version", "نسخه"), info.version.clone()));
            rows.push((self.theme.t("Path", "مسیر"), proc.exe.as_ref().map_or_else(|| self.theme.t("not readable without administrator", "بدون دسترسی مدیر خوانده نمی‌شود").to_owned(), |e| e.display().to_string())));
            for (name, value) in rows {
                if value.is_empty() {
                    continue;
                }
                ui.add(egui::Label::new(text::job(name, 11.0, pal.dim)));
                ui.add(egui::Label::new(text::job(&value, 12.5, pal.text)).wrap().selectable(true));
                ui.add_space(3.0);
            }
        });
        if let Some(a) = act {
            self.run_act(a);
        }
    }

    fn this_pc(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        let s = &self.now;
        ui.add(egui::Label::new(text::job(self.theme.t("This PC", "این رایانه"), 18.0, pal.text)));
        ui.add_space(2.0);
        ui.add(egui::Label::new(text::job(self.theme.t("Select a process to see its details.", "برای دیدن جزئیات، یک پردازش را انتخاب کنید."), 12.0, pal.dim)).wrap());
        ui.add_space(8.0);
        let mut items = vec![
            (CPU, self.theme.t("Processor", "پردازنده"), s.brand.clone(), format!("{} {}", s.cores.len(), self.theme.t("logical processors", "پردازنده‌ی منطقی"))),
            (MEMORY, self.theme.t("Memory", "حافظه"), human_size(s.total), format!("{} {}", human_size(s.total.saturating_sub(s.used)), self.theme.t("available", "در دسترس"))),
        ];
        for v in &s.volumes {
            items.push((DISK, self.theme.t("Storage", "فضای ذخیره"), v.name.clone(), format!("{} {} {}", human_size(v.free), self.theme.t("free of", "آزاد از"), human_size(v.total))));
        }
        for (name, down, up) in s.adapters.iter().filter(|a| a.1 + a.2 > 0.0).take(3) {
            items.push((NETWORK, self.theme.t("Network", "شبکه"), name.clone(), format!("↓ {}  ↑ {}", rate(*down), rate(*up))));
        }
        let up = System::uptime().unwrap_or(0);
        items.push((GPU, self.theme.t("System", "سیستم"), System::long_os_version().unwrap_or_default(), format!("{} {}d {:02}:{:02}", self.theme.t("up", "روشن"), up / 86400, up / 3600 % 24, up / 60 % 60)));
        for (color, kind, main, sub) in items {
            egui::Frame::new().fill(pal.card).corner_radius(10).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(6.0, 40.0), Sense::hover());
                    ui.painter().rect_filled(r, 3.0, color);
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(text::job(kind, 11.0, pal.dim)));
                        ui.add(egui::Label::new(text::job(&main, 13.0, pal.text)).wrap());
                        ui.add(egui::Label::new(text::job(&sub, 11.5, pal.dim)).wrap());
                    });
                });
            });
        }
    }

    fn status(&mut self, ui: &mut Ui) {
        let pal = self.theme.pal.clone();
        ui.horizontal(|ui| {
            let speed = match self.speed {
                0 => self.theme.t("Paused", "متوقف").to_owned(),
                ms => format!("{} {} s", self.theme.t("Every", "هر"), ms as f32 / 1000.0),
            };
            egui::ComboBox::from_id_salt("speed").selected_text(speed).width(90.0).show_ui(ui, |ui| {
                for (ms, name) in [(500, "0.5 s"), (1000, "1 s"), (2000, "2 s"), (5000, "5 s"), (0, "Paused")] {
                    ui.selectable_value(&mut self.speed, ms, name);
                }
            });
            let up = System::uptime().unwrap_or(0);
            let threads: u64 = self.now.procs.iter().map(|p| p.threads as u64).sum();
            let facts = [
                format!("{} {}d {}h {}m", self.theme.t("Up time", "روشن"), up / 86400, up / 3600 % 24, up / 60 % 60),
                format!("{} {}", self.theme.t("Available memory", "حافظه‌ی آزاد"), human_size(self.now.total.saturating_sub(self.now.used))),
                format!("{} {}", threads, self.theme.t("threads", "رشته")),
            ];
            for fact in facts {
                ui.separator();
                ui.add(egui::Label::new(text::job(&fact, 12.0, pal.dim)));
            }
            let hung = self.now.windows.values().filter(|w| w.1).count();
            if hung > 0 {
                ui.separator();
                ui.colored_label(WARN, format!("{} {hung}", self.theme.t("Not responding", "پاسخ نمی‌دهد")));
            }
            if !self.note.is_empty() {
                ui.separator();
                ui.add(egui::Label::new(text::job(&self.note, 12.5, WARN)).truncate());
                if self.noted.elapsed() > Duration::from_secs(8) {
                    self.note.clear();
                }
            }
        });
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some());
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        let pages = [(Key::Num1, Page::Processes), (Key::Num2, Page::Performance), (Key::Num3, Page::History), (Key::Num4, Page::Services), (Key::Num5, Page::Startup), (Key::Num6, Page::Connections)];
        for (key, page) in pages {
            if ctx.input(|i| i.modifiers.command) && pressed(key) {
                self.open(page);
            }
        }
        if !typing && self.confirm.is_none() && self.page == Page::Processes {
            if pressed(Key::Delete) {
                let pids = self.picked_pids();
                if let Some(proc) = pids.first().and_then(|pid| self.now.procs.iter().find(|p| p.pid == *pid)).cloned() {
                    let title = self.title(&proc);
                    self.run_act(Act::Ask(pids, title));
                }
            }
            if pressed(Key::Escape) {
                self.selected = None;
                self.filter.clear();
            }
        }
    }

    fn dialog(&mut self, ctx: &egui::Context) {
        let Some((pids, name)) = self.confirm.clone() else { return };
        egui::Window::new(self.theme.t("End task?", "بسته شود؟")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.add(egui::Label::new(text::job(&name, 16.0, self.theme.pal.text)));
            ui.label(format!("{} {}", pids.len(), self.theme.t("process(es). Unsaved work is lost.", "پردازش. کار ذخیره‌نشده از دست می‌رود.")));
            ui.horizontal(|ui| {
                if ui.button(egui::RichText::new(self.theme.t("End task", "ببند")).color(BAD)).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.confirm = None;
                    self.run_act(Act::End(pids.clone()));
                }
                if ui.button(self.theme.t("Cancel", "انصراف")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.confirm = None;
                }
            });
        });
    }
}

/// برچسب کوچک گرد؛ لبه‌ی راستش را برمی‌گرداند
pub(crate) fn badge(p: &egui::Painter, left: Pos2, label: &str, color: Color32) -> f32 {
    let galley = p.layout_job(text::job(label, 10.5, color));
    let r = Rect::from_min_size(pos2(left.x, left.y - 8.5), vec2(galley.size().x + 12.0, 17.0));
    p.rect_filled(r, 8.5, color.gamma_multiply(0.16));
    p.galley(r.center() - galley.size() / 2.0, galley, color);
    r.right()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.theme.follow(&ctx);
        self.budget = 6;
        self.take();
        self.keys(&ctx);
        self.pause_for_keys(&ctx);
        ctx.request_repaint_after(Duration::from_millis(1000));

        egui::Panel::top("tabs").show(ui, |ui| self.header(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        if self.page == Page::Processes && self.details && ui.available_width() > 880.0 {
            egui::Panel::right("details").resizable(false).exact_size(290.0).show(ui, |ui| self.side(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| match self.page {
            Page::Processes => {
                self.cards(ui);
                ui.add_space(6.0);
                self.table(ui);
            }
            Page::Performance => self.performance(ui),
            Page::History => self.history(ui),
            Page::Services => self.services(ui),
            Page::Startup => self.startup(ui),
            Page::Connections => self.connections(ui),
        });
        self.dialog(&ctx);
        // درخواست‌های آیکون و اطلاعات که در این فریم جا نشدند
        if self.budget == 0 {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, parent: u32, name: &str, cpu: f32) -> Proc {
        Proc { pid, parent, name: name.into(), cpu, mem: 10, started: pid as u64, ..Default::default() }
    }

    fn rows(procs: &[Proc], view: View, expanded: &HashSet<Pick>, filter: &str) -> Vec<Line> {
        let apps = HashSet::from(["chrome.exe".to_owned()]);
        layout(procs, &Shape { by: By::Cpu, descending: true, view, filter, expanded, closed: &HashSet::new(), apps: &apps, windows_dir: r"c:\windows\" })
    }

    #[test]
    fn grouped_rows_add_up() {
        let mut system = proc(4, 0, "System", 0.0);
        system.exe = None;
        let list = [proc(9, 1, "chrome.exe", 2.0), proc(11, 9, "chrome.exe", 3.0), proc(7, 1, "tool.exe", 9.0), system];
        let out = rows(&list, View::Grouped, &HashSet::new(), "");
        // سه سرتیتر و سه گروه
        assert_eq!(out.len(), 6);
        assert_eq!((out[0].section, out[1].count, out[1].cpu, out[1].mem), (Section::Apps, 2, 5.0, 20));
        let open = HashSet::from([Pick::Group(Section::Apps, "chrome.exe".into())]);
        let out = rows(&list, View::Grouped, &open, "");
        assert_eq!((out.len(), out[2].depth, out[2].cpu), (8, 1, 3.0));
        assert_eq!(rows(&list, View::Grouped, &HashSet::new(), "tool").len(), 2);
    }

    #[test]
    fn tree_follows_parents() {
        let list = [proc(10, 0, "a", 1.0), proc(20, 10, "b", 1.0), proc(30, 20, "c", 9.0), proc(40, 0, "d", 5.0)];
        let out = rows(&list, View::Tree, &HashSet::new(), "");
        let shape: Vec<(u32, usize)> = out.iter().map(|l| (l.pids[0], l.depth)).collect();
        assert_eq!(shape, [(40, 0), (10, 0), (20, 1), (30, 2)]);
        let closed = HashSet::from([Pick::Pid(10)]);
        assert_eq!(rows(&list, View::Tree, &closed, "").len(), 2);
        // والدی که بعد از فرزند ساخته شده، والد واقعی نیست
        let mut reused = [proc(10, 0, "a", 1.0), proc(5, 10, "old", 1.0)];
        reused[1].started = 1;
        assert!(rows(&reused, View::Tree, &HashSet::new(), "").iter().all(|l| l.depth == 0));
    }
}
