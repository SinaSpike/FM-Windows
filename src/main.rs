#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod archive;
mod chrome;
mod ops;
mod dock;
mod apps;
mod audio;
mod cleaner;
#[cfg(windows)]
mod com;
mod tray;
mod downloads;
mod engine;
mod shared;
mod procs;
mod tasks;
mod win;
mod fs_ops;
mod icons;
mod lucide;
mod sys;
mod search;
mod island;
mod setup;
mod settings_ui;
mod sysclip;
mod text;
mod theme;
mod trashbin;
mod ui;
mod views;
mod winshell;

use eframe::egui::{self, ColorImage, Key, Modifiers, TextureHandle};
use fs_ops::Entry;
use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};
use theme::Settings;

pub enum Preview {
    Image(ColorImage, u32, u32),
    Text(String),
    Folder(usize, usize),
    None,
}

pub enum Msg {
    Listed(u64, Result<Vec<Entry>, String>),
    Done(u64, Result<(), String>, Option<Undo>),
    Drives(Vec<(PathBuf, Option<(u64, u64)>)>),
    Thumb(PathBuf, Option<ColorImage>),
    Preview(PathBuf, Preview),
    Git(PathBuf, HashMap<String, char>),
    Trash(Vec<trash::TrashItem>),
    /// (لینوکس است؟، نام، مسیر)
    Cloud(Vec<(bool, String, PathBuf)>),
    Column(PathBuf, Vec<Entry>),
}

pub enum Undo {
    /// (مسیر فعلی، مسیر قبلی)
    Moved(Vec<(PathBuf, PathBuf)>),
    Created(Vec<PathBuf>),
    Trashed(Vec<trash::TrashItem>),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Name,
    Date,
    Type,
    Size,
}

#[derive(Clone, PartialEq)]
pub enum Special {
    Search(String),
    Sizes,
    Duplicates,
    Tag(usize),
    /// صفحه‌ی تنظیمات داخل تب
    Settings,
    /// سطل بازیافت
    Trash,
}

/// فیلترهای پنل «Filter»
#[derive(Clone, Default, PartialEq)]
pub struct Filter {
    pub kind: u8,
    pub date: u8,
    pub size: u8,
    pub tag: Option<usize>,
    pub ext: String,
}

pub struct Tab {
    pub id: u64,
    /// `None` یعنی صفحه‌ی خانه
    pub path: Option<PathBuf>,
    pub back: Vec<Option<PathBuf>>,
    pub forward: Vec<Option<PathBuf>>,
    pub entries: Vec<Entry>,
    /// ردیف‌های قابل دیدن (بعد از فیلتر و مرتب‌سازی)
    pub view: Vec<usize>,
    pub dirty: bool,
    pub selected: BTreeSet<PathBuf>,
    pub anchor: usize,
    pub cursor: usize,
    pub scroll_to: Option<usize>,
    pub filter: String,
    pub loading: u64,
    pub special: Option<Special>,
    pub cancel: Arc<AtomicBool>,
    pub refine: Filter,
    /// (عنوان گروه، شروع در view، تعداد کل)
    pub groups: Vec<(String, usize, usize)>,
    /// زمان شروع جست‌وجوی زنده در زیرپوشه‌ها
    pub search_at: Option<f64>,
}

impl Tab {
    fn new(id: u64, path: Option<PathBuf>) -> Self {
        Tab {
            id, path, back: vec![], forward: vec![], entries: vec![], view: vec![], dirty: true,
            selected: BTreeSet::new(), anchor: 0, cursor: 0, scroll_to: None, filter: String::new(),
            loading: 0, special: None, cancel: Arc::default(), refine: Filter::default(), groups: vec![], search_at: None,
        }
    }
}

pub struct Pane {
    pub tabs: Vec<Tab>,
    pub current: usize,
    pub address: Option<String>,
}

impl Pane {
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }
}

pub struct Job {
    pub id: u64,
    pub title: String,
    pub done: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    /// ۰ کار تازه، ۱ برگرداندن، ۲ انجام دوباره
    stack: u8,
}

pub enum NameKind {
    Folder,
    File,
    Rename(PathBuf),
}

pub enum Dialog {
    Name(NameKind, String),
    /// (موارد، حذف همیشگی)
    Delete(Vec<PathBuf>, bool),
    Conflict { paths: Vec<PathBuf>, dir: PathBuf, cut: bool, names: Vec<String> },
    Tag { index: Option<usize>, name: String, color: egui::Color32 },
    PinName(PathBuf, String),
    /// پاک کردن همیشگی از سطل بازیافت (شماره‌ها؛ خالی یعنی همه)
    Purge(Vec<usize>),
    Batch { paths: Vec<PathBuf>, pattern: String, find: String, replace: String },
}

#[derive(Clone)]
pub enum Action {
    Go(Option<PathBuf>),
    Back,
    Forward,
    Up,
    Refresh,
    Open(PathBuf),
    OpenSelected,
    NewTab(Option<PathBuf>),
    DuplicateTab,
    CloseTab(usize),
    SelectTab(usize),
    ReopenTab,
    Copy,
    Cut,
    Paste,
    Delete,
    Rename,
    NewFolder,
    NewFile,
    Undo,
    SelectAll,
    Split,
    OtherPane(bool),
    TogglePreview,
    ToggleSidebar,
    ToggleHidden,
    ToggleGrid,
    Settings,
    Palette,
    EditAddress,
    FocusFilter,
    Search,
    Sizes,
    Duplicates,
    Compress,
    Extract,
    CopyPath,
    Terminal,
    Pin,
    Unpin(PathBuf),
    SortBy(Sort),
    SetTag(Option<usize>),
    ShowTag(usize),
    Compress7z,
    OpenExternal,
    Windows(winshell::Change),
    PinToDock,
    /// باز کردن Dock، Task Manager یا Downloader
    Tool(&'static str),
    Redo,
    DeletePermanently,
    OpenOther(PathBuf),
    NewWindow,
    Compare,
    /// چرخاندن (درجه) یا تبدیل قالب عکس؛ همیشه فایل تازه می‌سازد
    Rotate(u16),
    Convert(&'static str),
    OpenSettings,
    OpenTrash,
    RenamePin(PathBuf),
    EditTag(Option<usize>),
    RemoveTag(usize),
    SetView(u8),
    SetGroup(u8),
    MoveTab(usize, usize),
    SplitTab(usize),
}

pub struct App {
    pub set: Settings,
    saved: String,
    pub panes: Vec<Pane>,
    pub active: usize,
    closed: Vec<Option<PathBuf>>,
    pub sort: (Sort, bool),
    pub drives: Vec<(PathBuf, Option<(u64, u64)>)>,
    pub places: Vec<(icons::Icon, &'static str, &'static str, PathBuf)>,
    pub jobs: Vec<Job>,
    undo: Vec<Undo>,
    redo: Vec<Undo>,
    pub trash: Vec<trash::TrashItem>,
    pub trash_selected: BTreeSet<usize>,
    pub cloud: Vec<(bool, String, PathBuf)>,
    pub columns: HashMap<PathBuf, Vec<Entry>>,
    pub collapsed: BTreeSet<String>,
    pub search_open: bool,
    pub settings_search: String,
    pub dragged_tab: Option<usize>,
    pub tasks_open: bool,
    pub tag_edit_color: bool,
    decorated: Option<bool>,
    clipboard: (Vec<PathBuf>, bool),
    pub dialog: Option<Dialog>,
    /// (متن جست‌وجو، ردیف انتخاب‌شده)
    pub palette: Option<(String, usize)>,
    pub focus_filter: bool,
    pub status: String,
    pub thumbs: HashMap<PathBuf, Option<TextureHandle>>,
    /// آیکون‌های خود ویندوز، و تعداد مجاز بارگذاری در این فریم
    pub sys_icons: HashMap<String, Option<TextureHandle>>,
    pub icon_budget: u8,
    /// آیا Dock و Island روشن‌اند (هنگام باز کردن صفحه‌ی تنظیمات خوانده می‌شود)
    pub addons: Option<(bool, bool)>,
    thumb_tx: Sender<PathBuf>,
    pub preview: Option<(PathBuf, Preview, Option<TextureHandle>)>,
    preview_wanted: Option<PathBuf>,
    next_id: u64,
    command_seen: f64,
    /// Ctrl+V این بار با رویداد Paste انجام شده؛ رها شدن V دوباره نچسباند
    pasted: bool,
    /// انتخاب با کشیدن کادر: (پنل، نقطه‌ی شروع در محتوا، انتخاب قبلی)
    pub band: Option<(usize, egui::Pos2, std::collections::BTreeSet<PathBuf>)>,
    /// (زمان اندازه‌گیری، مقدار) همپوشانی با Dock
    pub overlap: (f64, f32),
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub ctx: egui::Context,
    pub git: HashMap<PathBuf, HashMap<String, char>>,
    pub drag: Vec<PathBuf>,
    pub drop_targets: Vec<(egui::Rect, PathBuf)>,
    pub wallpaper: (String, Option<TextureHandle>),
    pub settings_page: usize,
    pub import: String,
    applied_font: String,
}

pub fn load_image(path: &Path, max: u32) -> Option<(ColorImage, u32, u32)> {
    if std::fs::metadata(path).ok()?.len() > 40_000_000 {
        return None;
    }
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let (w, h) = (img.width(), img.height());
    let small = img.thumbnail(max, max).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Some((ColorImage::from_rgba_unmultiplied(size, small.as_raw()), w, h))
}

fn make_preview(path: &Path) -> Preview {
    use std::io::Read;
    if path.is_dir() {
        let items = fs_ops::list(path).unwrap_or_default();
        let dirs = items.iter().filter(|e| e.is_dir).count();
        return Preview::Folder(dirs, items.len() - dirs);
    }
    if let Some((img, w, h)) = load_image(path, 640) {
        return Preview::Image(img, w, h);
    }
    let mut buf = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(8192).read_to_end(&mut buf));
    if read.is_ok() && !buf.is_empty() && !buf.contains(&0) {
        Preview::Text(String::from_utf8_lossy(&buf).into_owned())
    } else {
        Preview::None
    }
}

pub(crate) fn load_fonts(ctx: &egui::Context, chosen: &str) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    for (i, file) in [chosen, "segoeui.ttf", "tahoma.ttf"].iter().enumerate() {
        // فقط نام فایل داخل پوشه‌ی فونت‌ها
        if file.contains(['/', '\\']) || (i > 0 && *file == chosen) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(Path::new(&windir).join("Fonts").join(file)) {
            fonts.font_data.insert(file.to_string(), egui::FontData::from_owned(bytes).into());
            let family = fonts.families.entry(egui::FontFamily::Proportional).or_default();
            family.insert(i.min(family.len()), file.to_string());
        }
    }
    ctx.set_fonts(fonts);
}

/// ویندوز برای ریشه‌ی درایو (`"C:\"`) یک `"` اضافه می‌فرستد.
fn folder_argument(arg: std::ffi::OsString) -> PathBuf {
    let text = arg.to_string_lossy();
    match text.strip_suffix('"') {
        Some(rest) => PathBuf::from(format!("{}\\", rest.trim_end_matches('\\'))),
        None => PathBuf::from(&arg),
    }
}

impl App {
    fn new(ctx: egui::Context) -> Self {
        let set = Settings::load();
        load_fonts(&ctx, &set.font_file);
        set.apply(&ctx);
        icons::style(&ctx, set.outline_icons, set.stroke);
        let (tx, rx) = channel();

        // بندانگشتی‌ها در یک نخ جدا ساخته می‌شوند
        let (thumb_tx, thumb_rx) = channel::<PathBuf>();
        let (out, repaint) = (tx.clone(), ctx.clone());
        thread::spawn(move || {
            for path in thumb_rx {
                let image = load_image(&path, 160).map(|i| i.0);
                let _ = out.send(Msg::Thumb(path, image));
                repaint.request_repaint();
            }
        });

        use icons::Icon;
        // مسیرهای واقعی ویندوز (حتی وقتی OneDrive آن‌ها را جابه‌جا کرده)
        let places = [
            (Icon::Desktop, "Desktop", "دسکتاپ", dirs::desktop_dir()),
            (Icon::Download, "Downloads", "دانلودها", dirs::download_dir()),
            (Icon::Doc, "Documents", "اسناد", dirs::document_dir()),
            (Icon::Image, "Pictures", "تصاویر", dirs::picture_dir()),
            (Icon::Music, "Music", "موسیقی", dirs::audio_dir()),
            (Icon::Video, "Videos", "ویدیوها", dirs::video_dir()),
        ]
        .into_iter()
        .filter_map(|(i, en, fa, p)| p.filter(|p| p.is_dir()).map(|p| (i, en, fa, p)))
        .collect();

        let mut start: Vec<Option<PathBuf>> = std::env::args_os().nth(1).map(folder_argument).filter(|p| p.is_dir()).map(Some).into_iter().collect();
        let applied_font = set.font_file.clone();
        if start.is_empty() && set.restore {
            start = set.tabs.iter().filter(|p| p.is_dir()).cloned().map(Some).collect();
        }
        if start.is_empty() {
            start.push(None);
        }
        let tabs = start.into_iter().enumerate().map(|(i, p)| Tab::new(i as u64 + 1, p)).collect::<Vec<_>>();
        let count = tabs.len();
        let mut app = App {
            saved: set.serialize(), set, panes: vec![Pane { tabs, current: 0, address: None }], active: 0,
            closed: vec![], sort: (Sort::Name, true), drives: vec![], places, jobs: vec![], undo: vec![],
            clipboard: (vec![], false), dialog: None, redo: vec![], trash: vec![], trash_selected: BTreeSet::new(),
            cloud: vec![], columns: HashMap::new(), collapsed: BTreeSet::new(), search_open: false, settings_search: String::new(),
            dragged_tab: None, tasks_open: false, tag_edit_color: false, decorated: None, palette: None, focus_filter: false,
            status: String::new(), thumbs: HashMap::new(), sys_icons: HashMap::new(), icon_budget: 0, addons: None, thumb_tx, preview: None, preview_wanted: None,
            next_id: count as u64 + 1, command_seen: -1.0, pasted: false, band: None, overlap: (-9.0, 0.0), tx, rx, ctx, git: HashMap::new(), drag: vec![],
            drop_targets: vec![], wallpaper: Default::default(), settings_page: 1, import: String::new(), applied_font,
        };
        app.refresh_drives();
        app.spawn(|| Msg::Cloud(winshell::cloud_folders()));
        for i in 0..count {
            app.panes[0].current = i;
            app.reload(0);
        }
        app.panes[0].current = 0;
        app
    }

    pub fn t(&self, en: &'static str, fa: &'static str) -> &'static str {
        if self.set.persian { fa } else { en }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn spawn(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn refresh_drives(&self) {
        self.spawn(|| {
            let roots: Vec<PathBuf> = if cfg!(windows) {
                (b'A'..=b'Z').map(|c| PathBuf::from(format!("{}:\\", c as char))).filter(|p| p.exists()).collect()
            } else {
                vec![PathBuf::from("/")]
            };
            Msg::Drives(roots.into_iter().map(|p| { let s = fs_ops::disk_space(&p); (p, s) }).collect())
        });
    }

    pub fn request_thumb(&mut self, path: &Path) {
        if !self.thumbs.contains_key(path) {
            if self.thumbs.len() > 600 {
                self.thumbs.clear();
            }
            self.thumbs.insert(path.to_owned(), None);
            let _ = self.thumb_tx.send(path.to_owned());
        }
    }

    /// بارگذاری تب فعال یک پنل (پوشه، جست‌وجو، حجم‌ها یا تکراری‌ها).
    pub fn reload(&mut self, pane: usize) {
        let req = self.id();
        let tab = self.panes[pane].tab_mut();
        tab.cancel.store(true, Relaxed);
        tab.cancel = Arc::default();
        tab.loading = 0;
        tab.dirty = true;
        let Some(path) = tab.path.clone() else {
            tab.entries.clear();
            if tab.special == Some(Special::Trash) {
                self.refresh_trash();
            }
            return;
        };
        tab.loading = req;
        let (special, cancel) = (tab.special.clone(), tab.cancel.clone());
        let tagged: Vec<PathBuf> = match special {
            Some(Special::Tag(n)) => self.set.tags.iter().filter(|t| t.0 == n).map(|t| t.1.clone()).collect(),
            _ => vec![],
        };
        if self.set.git && special.is_none() && archive::split(&path).is_none() {
            let dir = path.clone();
            self.spawn(move || {
                let status = winshell::git_status(&dir);
                Msg::Git(dir, status)
            });
        }
        self.spawn(move || {
            let alive = || !cancel.load(Relaxed);
            let result = match special {
                None => match archive::split(&path) {
                    Some((file, inner)) => archive::list(&file, &inner),
                    None => fs_ops::list(&path),
                },
                Some(Special::Tag(_)) => Ok(tagged.iter().filter_map(|p| fs_ops::stat(p)).collect()),
                Some(Special::Search(q)) => Ok(fs_ops::search(&path, &q, 5000, &alive)),
                Some(Special::Sizes) => fs_ops::sizes(&path, &alive),
                Some(Special::Duplicates) => Ok(fs_ops::duplicates(&path, &alive)),
                Some(Special::Settings | Special::Trash) => Ok(vec![]),
            };
            Msg::Listed(req, result.map_err(|e| e.to_string()))
        });
    }

    fn sort_entries(entries: &mut [Entry], (key, ascending): (Sort, bool)) {
        entries.sort_by_cached_key(|e| e.name.to_lowercase());
        match key {
            Sort::Name => {}
            Sort::Date => entries.sort_by_key(|e| e.modified),
            Sort::Type => entries.sort_by_cached_key(|e| e.ext()),
            Sort::Size => entries.sort_by_key(|e| e.size),
        }
        if !ascending {
            entries.reverse();
        }
        entries.sort_by_key(|e| !e.is_dir); // پایدار: پوشه‌ها همیشه اول
    }

    pub fn update_views(&mut self) {
        let (hidden, group) = (self.set.hidden, self.set.group as u8);
        let now = std::time::SystemTime::now();
        for tab in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
            if !tab.dirty {
                continue;
            }
            tab.dirty = false;
            let query = fs_ops::Query::new(&tab.filter);
            let mut view: Vec<usize> = (0..tab.entries.len())
                .filter(|&i| {
                    let e = &tab.entries[i];
                    (hidden || !e.hidden) && query.matches(&e.name) && ops::passes(&tab.refine, e, &self.set.tags, now)
                })
                .collect();
            tab.groups.clear();
            // نتایج «حجم» و «تکراری» ترتیب خودشان را دارند
            if group > 0 && !matches!(tab.special, Some(Special::Sizes | Special::Duplicates)) {
                let keys: Vec<(i64, String)> = tab.entries.iter().map(|e| ops::group_of(group, e, now, self.set.persian)).collect();
                view.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
                let mut shown = vec![];
                let mut at = 0;
                while at < view.len() {
                    let key = &keys[view[at]];
                    let count = view[at..].iter().take_while(|&&i| &keys[i] == key).count();
                    tab.groups.push((key.1.clone(), shown.len(), count));
                    if !self.collapsed.contains(&key.1) {
                        shown.extend_from_slice(&view[at..at + count]);
                    }
                    at += count;
                }
                view = shown;
            }
            tab.view = view;
            tab.cursor = tab.cursor.min(tab.view.len().saturating_sub(1));
            tab.anchor = tab.anchor.min(tab.view.len().saturating_sub(1));
        }
    }

    pub fn mark_dirty(&mut self) {
        self.panes.iter_mut().flat_map(|p| &mut p.tabs).for_each(|t| t.dirty = true);
    }

    fn receive(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Drives(d) => self.drives = d,
                Msg::Trash(mut items) => {
                    items.sort_by_key(|i| std::cmp::Reverse(i.time_deleted));
                    self.trash = items;
                    self.trash_selected.clear();
                }
                Msg::Cloud(list) => self.cloud = list,
                Msg::Column(dir, mut entries) => {
                    Self::sort_entries(&mut entries, self.sort);
                    self.columns.insert(dir, entries);
                }
                Msg::Git(dir, status) => {
                    self.git.insert(dir, status);
                }
                Msg::Thumb(path, image) => {
                    let texture = image.map(|i| self.ctx.load_texture("thumb", i, Default::default()));
                    self.thumbs.insert(path, texture);
                }
                Msg::Preview(path, preview) => {
                    if self.preview_wanted.as_ref() == Some(&path) {
                        let texture = match &preview {
                            Preview::Image(i, ..) => Some(self.ctx.load_texture("preview", i.clone(), Default::default())),
                            _ => None,
                        };
                        self.preview = Some((path, preview, texture));
                    }
                }
                Msg::Listed(req, result) => {
                    let sort = self.sort;
                    let Some(tab) = self.panes.iter_mut().flat_map(|p| &mut p.tabs).find(|t| t.loading == req) else { continue };
                    tab.loading = 0;
                    tab.dirty = true;
                    match result {
                        Ok(mut entries) => {
                            if !matches!(tab.special, Some(Special::Sizes | Special::Duplicates)) {
                                Self::sort_entries(&mut entries, sort);
                            }
                            tab.selected.retain(|p| entries.iter().any(|e| &e.path == p));
                            tab.entries = entries;
                        }
                        Err(e) => {
                            tab.entries.clear();
                            self.status = e;
                        }
                    }
                }
                Msg::Done(id, result, undo) => {
                    let stack = self.jobs.iter().find(|j| j.id == id).map_or(0, |j| j.stack);
                    self.jobs.retain(|j| j.id != id);
                    self.status = result.err().unwrap_or_else(|| self.t("Done", "انجام شد").into());
                    if let Some(Undo::Moved(list)) = &undo {
                        for (new, old) in list {
                            self.set.moved(old, new);
                        }
                    }
                    match stack {
                        1 => self.redo.extend(undo),
                        2 => self.undo.extend(undo),
                        _ => {
                            if undo.is_some() {
                                self.redo.clear();
                            }
                            self.undo.extend(undo);
                        }
                    }
                    self.columns.clear();
                    self.thumbs.clear();
                    self.preview_wanted = None;
                    self.refresh_drives();
                    for pane in 0..self.panes.len() {
                        let tab = self.panes[pane].tab_mut();
                        if matches!(tab.special, None | Some(Special::Trash)) {
                            self.reload(pane);
                        } else {
                            tab.entries.retain(|e| e.path.exists());
                            tab.dirty = true;
                        }
                    }
                }
            }
        }
    }

    /// یک کار پس‌زمینه با پیشرفت و امکان لغو.
    fn run_job(
        &mut self,
        title: &str,
        measure: Vec<PathBuf>,
        work: impl FnOnce(&mut fs_ops::Progress) -> (Result<(), String>, Option<Undo>) + Send + 'static,
    ) {
        let id = self.id();
        let job = Job { id, title: title.into(), done: Arc::default(), total: Arc::default(), cancel: Arc::default(), paused: Arc::default(), stack: 0 };
        let (done, total, cancel, paused) = (job.done.clone(), job.total.clone(), job.cancel.clone(), job.paused.clone());
        self.jobs.push(job);
        self.spawn(move || {
            total.store(fs_ops::total_size(&measure), Relaxed);
            let (result, undo) = work(&mut |n| {
                done.fetch_add(n, Relaxed);
                while paused.load(Relaxed) && !cancel.load(Relaxed) {
                    thread::sleep(std::time::Duration::from_millis(100));
                }
                !cancel.load(Relaxed)
            });
            Msg::Done(id, result, undo)
        });
    }

    /// انتخاب‌های قابل دیدن، به ترتیب نمایش.
    pub fn selection(&self) -> Vec<PathBuf> {
        let tab = self.panes[self.active].tab();
        if tab.selected.is_empty() {
            return vec![];
        }
        tab.view.iter().map(|&i| &tab.entries[i].path).filter(|p| tab.selected.contains(*p)).cloned().collect()
    }

    pub fn here(&self) -> Option<PathBuf> {
        self.panes[self.active].tab().path.clone()
    }

    fn navigate(&mut self, path: Option<PathBuf>) {
        if let Some(p) = &path {
            if !p.is_dir() && archive::split(p).is_none() {
                self.status = format!("{}: {}", self.t("Not a folder", "پوشه نیست"), p.display());
                return;
            }
        }
        let tab = self.panes[self.active].tab_mut();
        if tab.path == path && tab.special.is_none() {
            tab.filter.clear();
            tab.dirty = true;
            return self.reload(self.active);
        }
        let old = std::mem::replace(&mut tab.path, path);
        tab.back.push(old);
        tab.forward.clear();
        self.after_move();
    }

    fn after_move(&mut self) {
        let pane = &mut self.panes[self.active];
        pane.address = None;
        let tab = pane.tab_mut();
        tab.entries.clear();
        tab.view.clear();
        tab.selected.clear();
        tab.filter.clear();
        tab.refine = Filter::default();
        tab.search_at = None;
        tab.special = None;
        tab.anchor = 0;
        tab.cursor = 0;
        tab.scroll_to = Some(0);
        self.status.clear();
        self.reload(self.active);
    }

    fn add_tab(&mut self, path: Option<PathBuf>) {
        let id = self.id();
        let pane = &mut self.panes[self.active];
        pane.tabs.insert(pane.current + 1, Tab::new(id, path));
        pane.current += 1;
        pane.address = None;
        self.reload(self.active);
    }

    fn start_special(&mut self, special: Special) {
        if self.here().is_none() {
            self.status = self.t("Open a folder first", "اول یک پوشه را باز کنید").into();
            return;
        }
        let tab = self.panes[self.active].tab_mut();
        tab.filter.clear();
        tab.selected.clear();
        tab.entries.clear();
        tab.view.clear();
        tab.special = Some(special);
        self.reload(self.active);
    }

    pub fn in_archive(&self) -> bool {
        self.here().is_some_and(|p| archive::split(&p).is_some())
    }

    fn paste(&mut self) {
        let Some(dir) = self.here() else { return };
        let virtual_copy = self.clipboard.0.iter().any(|p| !p.exists() && archive::split(p).is_some());
        let (paths, cut) = if cfg!(windows) {
            sysclip::read().unwrap_or_else(|| if virtual_copy { self.clipboard.clone() } else { Default::default() })
        } else {
            self.clipboard.clone()
        };
        if paths.is_empty() {
            return self.paste_text(dir);
        }
        if cut {
            self.clipboard.0.clear();
            sysclip::clear();
        }
        self.transfer(paths, dir, cut);
    }

    fn dropped_from_outside(&mut self) {
        let files: Vec<PathBuf> = self.ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if files.is_empty() {
            return;
        }
        // winit جای رها کردن را نمی‌دهد؛ از خود ویندوز می‌پرسیم
        let at = win::cursor().zip(win::client_origin("FM")).map(|((x, y), (ox, oy))| {
            let scale = self.ctx.pixels_per_point();
            egui::pos2((x - ox) / scale, (y - oy) / scale)
        });
        let under = at.and_then(|p| self.drop_targets.iter().rev().find(|(r, _)| r.contains(p)).map(|t| t.1.clone()));
        let Some(dir) = under.or_else(|| self.here()) else { return };
        // رها کردن روی همان پوشه‌ی خودش کاری نمی‌کند
        let files: Vec<PathBuf> = files.into_iter().filter(|f| f.parent() != Some(dir.as_path()) && *f != dir).collect();
        if !files.is_empty() {
            self.transfer(files, dir, false);
        }
    }

    fn move_cursor(&mut self, delta: isize, extend: bool) {
        let tab = self.panes[self.active].tab_mut();
        if tab.view.is_empty() {
            return;
        }
        let last = tab.view.len() as isize - 1;
        let next = if tab.selected.is_empty() { 0 } else { (tab.cursor as isize).saturating_add(delta).clamp(0, last) as usize };
        if !extend {
            tab.anchor = next;
        }
        tab.cursor = next;
        tab.scroll_to = Some(next);
        let (a, b) = (tab.anchor.min(last as usize), next);
        tab.selected = tab.view[a.min(b)..=a.max(b)].iter().map(|&i| tab.entries[i].path.clone()).collect();
    }

    pub fn apply(&mut self, action: Action) {
        let active = self.active;
        use Action as A;
        if self.in_archive()
            && matches!(action, A::DeletePermanently | A::Rotate(_) | A::Convert(_) | A::Paste | A::Delete | A::Rename | A::NewFolder | A::NewFile | A::Cut | A::Compress | A::Compress7z | A::Extract | A::Search | A::Sizes | A::Duplicates | A::Terminal | A::Pin | A::SetTag(_) | A::OtherPane(true))
        {
            self.status = self.t("Archives are read-only: copy items out first", "فایل فشرده فقط‌خواندنی است؛ اول موارد را بیرون کپی کنید").into();
            return;
        }
        match action {
            Action::Go(p) => self.navigate(p),
            Action::Back => {
                let tab = self.panes[active].tab_mut();
                if let Some(p) = tab.back.pop() {
                    tab.forward.push(std::mem::replace(&mut tab.path, p));
                    self.after_move();
                }
            }
            Action::Forward => {
                let tab = self.panes[active].tab_mut();
                if let Some(p) = tab.forward.pop() {
                    tab.back.push(std::mem::replace(&mut tab.path, p));
                    self.after_move();
                }
            }
            Action::Up => {
                if let Some(p) = self.here() {
                    self.navigate(p.parent().map(Path::to_owned));
                }
            }
            Action::Refresh => {
                self.refresh_drives();
                self.thumbs.clear();
                self.preview_wanted = None;
                self.reload(active);
            }
            Action::Open(p) => {
                let inside = archive::split(&p).filter(|(_, inner)| !inner.is_empty());
                let folder_entry = self.panes[active].tab().entries.iter().any(|e| e.path == p && e.is_dir);
                if p.is_dir() || folder_entry || (archive::kind(&p).is_some() && p.is_file()) {
                    self.navigate(Some(p));
                } else if let Some((file, inner)) = inside {
                    // فایل داخل آرشیو: در پوشه‌ی موقت استخراج و باز می‌شود
                    let temp = std::env::temp_dir().join(format!("FM-{}-{}", std::process::id(), self.id()));
                    let title = self.t("Opening", "در حال باز کردن");
                    self.run_job(title, vec![], move |progress| {
                        let result = std::fs::create_dir_all(&temp)
                            .and_then(|()| archive::extract(&file, &inner, &temp, progress))
                            .and_then(|p| sys::open(p));
                        (result.map_err(|e| e.to_string()), None)
                    });
                } else if let Err(e) = sys::open(&p) {
                    self.status = e.to_string();
                }
            }
            Action::OpenSelected => {
                if let Some(p) = self.selection().first() {
                    self.apply(Action::Open(p.clone()));
                }
            }
            Action::NewTab(p) => self.add_tab(p),
            Action::DuplicateTab => self.add_tab(self.here()),
            Action::CloseTab(i) => {
                let pane = &mut self.panes[active];
                if pane.tabs.len() > 1 && i < pane.tabs.len() {
                    let tab = pane.tabs.remove(i);
                    tab.cancel.store(true, Relaxed);
                    self.closed.push(tab.path);
                    if i < pane.current || pane.current == pane.tabs.len() {
                        pane.current -= 1;
                    }
                    pane.address = None;
                }
            }
            Action::SelectTab(i) => {
                self.panes[active].current = i;
                self.panes[active].address = None;
                // ممکن است فایل‌ها از آخرین بار تغییر کرده باشند
                if self.panes[active].tab().special.is_none() {
                    self.reload(active);
                }
            }
            Action::ReopenTab => {
                if let Some(p) = self.closed.pop() {
                    self.add_tab(p);
                }
            }
            Action::Copy | Action::Cut => {
                let paths = self.selection();
                if !paths.is_empty() {
                    let cut = matches!(action, Action::Cut);
                    if self.in_archive() {
                        sysclip::clear();
                    } else if !sysclip::write(&paths, cut) {
                        let joined: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
                        self.ctx.copy_text(joined.join("\n"));
                    }
                    let verb = if cut { self.t("cut", "برش شد") } else { self.t("copied", "کپی شد") };
                    self.status = format!("{} {verb}", paths.len());
                    self.clipboard = (paths, cut);
                }
            }
            Action::Paste => self.paste(),
            Action::Delete => {
                let paths = self.selection();
                if !paths.is_empty() {
                    if self.set.confirm_delete {
                        self.dialog = Some(Dialog::Delete(paths, false));
                    } else {
                        self.delete(paths, false);
                    }
                }
            }
            // حذف همیشگی همیشه تأیید می‌خواهد
            Action::DeletePermanently => {
                let paths = self.selection();
                if !paths.is_empty() {
                    self.dialog = Some(Dialog::Delete(paths, true));
                }
            }
            Action::Redo => self.history(true),
            Action::OpenOther(p) => self.open_other(p),
            Action::NewWindow => {
                let here = self.here().map(|p| p.display().to_string());
                if let Err(e) = shared::launch(&here.iter().map(String::as_str).collect::<Vec<_>>()) {
                    self.status = e.to_string();
                }
            }
            Action::Compare => self.compare(),
            Action::Rotate(degrees) => self.images(Some(degrees), None),
            Action::Convert(ext) => self.images(None, Some(ext)),
            Action::OpenSettings => {
                self.addons = None;
                self.open_page(Special::Settings);
            }
            Action::OpenTrash => self.open_page(Special::Trash),
            Action::RenamePin(p) => {
                let name = self.pin_name(&p);
                self.dialog = Some(Dialog::PinName(p, name));
            }
            Action::EditTag(index) => {
                let (name, color) = match index {
                    Some(n) => (self.set.tag_name(n), self.set.tag_color(n)),
                    None => (String::new(), egui::Color32::from_rgb(236, 72, 153)),
                };
                self.dialog = Some(Dialog::Tag { index, name, color });
            }
            Action::RemoveTag(n) => {
                self.set.remove_tag(n);
                for pane in 0..self.panes.len() {
                    for tab in &mut self.panes[pane].tabs {
                        tab.refine.tag = None;
                        if matches!(tab.special, Some(Special::Tag(_))) {
                            tab.special = None;
                        }
                        tab.dirty = true;
                    }
                    self.reload(pane);
                }
            }
            Action::SetView(v) => {
                self.set.view = v as f32;
                self.columns.clear();
            }
            Action::SetGroup(g) => {
                self.set.group = g as f32;
                self.collapsed.clear();
                self.mark_dirty();
            }
            Action::MoveTab(from, to) => {
                let pane = &mut self.panes[active];
                if from < pane.tabs.len() && to < pane.tabs.len() && from != to {
                    let current = pane.tab().id;
                    let tab = pane.tabs.remove(from);
                    pane.tabs.insert(to, tab);
                    pane.current = pane.tabs.iter().position(|t| t.id == current).unwrap_or(0);
                }
            }
            Action::SplitTab(i) => self.split_tab(i),
            Action::Rename => {
                let paths = self.selection();
                match paths.as_slice() {
                    [] => {}
                    [one] => {
                        let name = one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        self.dialog = Some(Dialog::Name(NameKind::Rename(one.clone()), name));
                    }
                    _ => self.dialog = Some(Dialog::Batch { paths, pattern: "{name}".into(), find: String::new(), replace: String::new() }),
                }
            }
            Action::NewFolder | Action::NewFile => {
                if self.here().is_some() {
                    let kind = if matches!(action, Action::NewFolder) { NameKind::Folder } else { NameKind::File };
                    self.dialog = Some(Dialog::Name(kind, String::new()));
                }
            }
            Action::Undo => self.history(false),
            Action::SelectAll => {
                let tab = self.panes[active].tab_mut();
                tab.selected = tab.view.iter().map(|&i| tab.entries[i].path.clone()).collect();
            }
            Action::Split => {
                if self.panes.len() == 2 {
                    let removed = self.panes.remove(1 - active);
                    removed.tabs.iter().for_each(|t| t.cancel.store(true, Relaxed));
                    self.active = 0;
                } else {
                    let id = self.id();
                    let here = self.here();
                    self.panes.push(Pane { tabs: vec![Tab::new(id, here)], current: 0, address: None });
                    self.active = 1;
                    self.reload(1);
                }
            }
            Action::OtherPane(moving) => {
                if self.panes.len() == 2 {
                    let paths = self.selection();
                    let target = self.panes[1 - active].tab().path.clone();
                    // مستقیم، بدون دست زدن به کلیپ‌بورد
                    if let (false, Some(dir)) = (paths.is_empty(), target) {
                        self.transfer(paths, dir, moving);
                    }
                }
            }
            Action::TogglePreview => self.set.preview = !self.set.preview,
            Action::ToggleSidebar => self.set.sidebar = !self.set.sidebar,
            Action::ToggleHidden => {
                self.set.hidden = !self.set.hidden;
                self.mark_dirty();
            }
            Action::ToggleGrid => self.set.view = if self.set.view == 1.0 { 0.0 } else { 1.0 },
            Action::Settings => self.open_page(Special::Settings),
            Action::Palette => self.palette = Some((String::new(), 0)),
            Action::EditAddress => {
                let text = self.here().map(|p| p.display().to_string()).unwrap_or_default();
                self.panes[active].address = Some(text);
            }
            Action::FocusFilter => {
                self.search_open = true;
                self.focus_filter = true;
            }
            Action::Search => {
                let query = self.panes[active].tab().filter.trim().to_owned();
                if query.is_empty() {
                    self.search_open = true;
                    self.focus_filter = true;
                    self.status = self.t("Type a name, then press Enter", "نام را بنویسید و Enter بزنید").into();
                } else {
                    self.start_special(Special::Search(query));
                }
            }
            Action::Sizes => self.start_special(Special::Sizes),
            Action::Duplicates => self.start_special(Special::Duplicates),
            Action::Compress => {
                let paths = self.selection();
                if let (false, Some(dir)) = (paths.is_empty(), self.here()) {
                    let title = self.t("Compressing", "در حال فشرده‌سازی");
                    self.run_job(title, paths.clone(), move |progress| match fs_ops::zip_create(&paths, &dir, progress) {
                        Ok(p) => (Ok(()), Some(Undo::Created(vec![p]))),
                        Err(e) => (Err(e.to_string()), None),
                    });
                }
            }
            Action::Extract => {
                let archives: Vec<PathBuf> = self.selection().into_iter().filter(|p| archive::kind(p).is_some() || archive::is_rar(p)).collect();
                if let (false, Some(dir)) = (archives.is_empty(), self.here()) {
                    let title = self.t("Extracting", "در حال استخراج");
                    self.run_job(title, vec![], move |progress| {
                        let (mut created, mut errors) = (vec![], vec![]);
                        for a in &archives {
                            let result = if archive::is_rar(a) { archive::extract_rar(a, &dir) } else { archive::extract(a, "", &dir, progress) };
                            match result {
                                Ok(p) => created.push(p),
                                Err(e) => errors.push(e.to_string()),
                            }
                        }
                        let undo = (!created.is_empty()).then_some(Undo::Created(created));
                        (if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) }, undo)
                    });
                }
            }
            Action::Compress7z => {
                let paths = self.selection();
                if let (false, Some(dir)) = (paths.is_empty(), self.here()) {
                    let title = self.t("Compressing", "در حال فشرده‌سازی");
                    self.run_job(title, paths.clone(), move |progress| match archive::create_7z(&paths, &dir, progress) {
                        Ok(p) => (Ok(()), Some(Undo::Created(vec![p]))),
                        Err(e) => (Err(e.to_string()), None),
                    });
                }
            }
            Action::PinToDock => {
                let paths = self.selection();
                if let Err(e) = paths.iter().try_for_each(|p| dock::pin_external(p)) {
                    self.status = e.to_string();
                }
            }
            Action::Tool(flag) => {
                if let Err(e) = shared::launch(&[flag]) {
                    self.status = e.to_string();
                }
            }
            Action::OpenExternal => {
                if let Some(Err(e)) = self.selection().first().map(|p| sys::open(p)) {
                    self.status = e.to_string();
                }
            }
            Action::SetTag(tag) => {
                for p in self.selection() {
                    self.set.tags.retain(|t| t.1 != p);
                    if let Some(n) = tag {
                        self.set.tags.push((n, p));
                    }
                }
            }
            Action::ShowTag(n) => {
                if self.here().is_none() {
                    self.navigate(dirs::home_dir());
                }
                self.start_special(Special::Tag(n));
            }
            Action::Windows(change) => {
                self.status = match winshell::apply(change) {
                    Ok(()) => self.t("Done", "انجام شد").into(),
                    Err(e) => e,
                };
            }
            Action::CopyPath => {
                let mut paths = self.selection();
                if paths.is_empty() {
                    paths.extend(self.here());
                }
                let joined: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
                self.ctx.copy_text(joined.join("\n"));
                self.status = self.t("Path copied", "مسیر کپی شد").into();
            }
            Action::Terminal => {
                if let Some(dir) = self.here() {
                    use std::process::Command;
                    let result = if cfg!(windows) {
                        Command::new("wt").arg("-d").arg(&dir).spawn().or_else(|_| Command::new("cmd").args(["/C", "start", "cmd"]).current_dir(&dir).spawn())
                    } else {
                        Command::new("x-terminal-emulator").current_dir(&dir).spawn()
                    };
                    if let Err(e) = result {
                        self.status = e.to_string();
                    }
                }
            }
            Action::Pin => {
                let target = self.selection().into_iter().find(|p| p.is_dir()).or_else(|| self.here());
                if let Some(p) = target {
                    if !self.set.pinned.contains(&p) {
                        self.set.pinned.push(p);
                    }
                }
            }
            Action::Unpin(p) => self.set.pinned.retain(|x| x != &p),
            Action::SortBy(key) => {
                self.sort = (key, self.sort.0 != key || !self.sort.1);
                let sort = self.sort;
                for tab in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
                    Self::sort_entries(&mut tab.entries, sort);
                    tab.dirty = true;
                }
            }
        }
    }

    fn shortcuts(&mut self, actions: &mut Vec<Action>) {
        if self.dialog.is_some() || self.palette.is_some() {
            return;
        }
        let ctx = self.ctx.clone();
        let typing = ctx.egui_wants_keyboard_input();
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        ctx.input_mut(|i| {
            // در چیدمان غیرلاتین (مثل فارسی) کلید فیزیکی ملاک است
            for event in &mut i.events {
                if let egui::Event::Key { key, physical_key: Some(physical), modifiers, .. } = event {
                    if modifiers.command && !modifiers.alt && physical.name().len() == 1 && key.name().len() != 1 {
                        *key = *physical;
                    }
                }
            }
            // ترکیب‌های با Shift باید اول بررسی شوند
            for (m, k, a) in [
                (cmd_shift, Key::P, Action::Palette),
                (cmd_shift, Key::T, Action::ReopenTab),
                (cmd_shift, Key::N, Action::NewFolder),
                (cmd, Key::N, Action::NewWindow),
                (cmd_shift, Key::F, Action::Search),
                (cmd, Key::F, Action::FocusFilter),
                (cmd, Key::L, Action::EditAddress),
            ] {
                if i.consume_key(m, k) {
                    actions.push(a);
                }
            }
        });
        if typing {
            return;
        }
        let page = 15;
        let mut moves = vec![];
        let mut typed = None;
        ctx.input_mut(|i| {
            if i.modifiers.command {
                self.command_seen = i.time;
            }
            for event in &i.events {
                match event {
                    egui::Event::Copy => actions.push(Action::Copy),
                    // ویندوز Shift+Delete را «برش» می‌فرستد
                    egui::Event::Cut if i.modifiers.shift && !i.modifiers.command => actions.push(Action::DeletePermanently),
                    egui::Event::Cut => actions.push(Action::Cut),
                    // متن در کلیپ‌بورد: کلید V فقط به صورت Paste می‌رسد
                    egui::Event::Paste(_) => {
                        actions.push(Action::Paste);
                        self.pasted = true;
                    }
                    // فایل در کلیپ‌بورد رویداد Paste نمی‌دهد؛ رها شدن V همیشه می‌آید
                    egui::Event::Key { key: Key::V, pressed: false, modifiers, .. } => {
                        if !std::mem::take(&mut self.pasted) && (modifiers.command || i.time - self.command_seen < 1.0) {
                            actions.push(Action::Paste);
                        }
                    }
                    egui::Event::Text(t) if t.trim() != "" => typed = Some(t.to_lowercase()),
                    _ => {}
                }
            }
            for (key, delta) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1), (Key::PageUp, -page), (Key::PageDown, page), (Key::Home, isize::MIN), (Key::End, isize::MAX)] {
                if !i.modifiers.alt {
                    let shift = i.modifiers.shift;
                    if i.consume_key(Modifiers::NONE, key) {
                        moves.push((delta, shift));
                    }
                }
            }
            for (m, k, a) in [
                (Modifiers::ALT, Key::ArrowLeft, Action::Back),
                (Modifiers::ALT, Key::ArrowRight, Action::Forward),
                (Modifiers::ALT, Key::ArrowUp, Action::Up),
                (cmd, Key::A, Action::SelectAll),
                (cmd, Key::T, Action::DuplicateTab),
                (cmd, Key::Y, Action::Redo),
                (cmd, Key::Z, Action::Undo),
                (cmd, Key::Comma, Action::OpenSettings),
                (Modifiers::SHIFT, Key::Delete, Action::DeletePermanently),
                (cmd, Key::H, Action::ToggleHidden),
                (cmd, Key::G, Action::ToggleGrid),
                (cmd, Key::B, Action::ToggleSidebar),
                (Modifiers::NONE, Key::Backspace, Action::Up),
                (Modifiers::NONE, Key::F2, Action::Rename),
                (Modifiers::NONE, Key::F3, Action::Split),
                (Modifiers::NONE, Key::F4, Action::TogglePreview),
                (Modifiers::NONE, Key::Space, Action::TogglePreview),
                (Modifiers::NONE, Key::F5, Action::Refresh),
                (Modifiers::NONE, Key::F6, Action::OtherPane(false)),
                (Modifiers::NONE, Key::F7, Action::OtherPane(true)),
                (Modifiers::NONE, Key::Delete, Action::Delete),
                (Modifiers::NONE, Key::Enter, Action::OpenSelected),
            ] {
                if i.consume_key(m, k) {
                    actions.push(a);
                }
            }
            if i.consume_key(cmd, Key::W) {
                actions.push(Action::CloseTab(self.panes[self.active].current));
            }
        });
        for (delta, extend) in moves {
            self.move_cursor(delta, extend);
        }
        // تایپ حرف اول نام، به آن می‌پرد
        if let Some(prefix) = typed {
            let tab = self.panes[self.active].tab_mut();
            if let Some(n) = tab.view.iter().position(|&i| tab.entries[i].name.to_lowercase().starts_with(&prefix)) {
                let p = tab.entries[tab.view[n]].path.clone();
                tab.selected = [p].into();
                tab.cursor = n;
                tab.anchor = n;
                tab.scroll_to = Some(n);
            }
        }
    }

    fn update_preview(&mut self) {
        if !self.set.preview {
            return;
        }
        let tab = self.panes[self.active].tab();
        let wanted = if tab.selected.len() == 1 { tab.selected.first().cloned() } else { None };
        if wanted != self.preview_wanted {
            self.preview_wanted = wanted.clone();
            self.preview = None;
            if let Some(p) = wanted {
                self.spawn(move || {
                    let preview = make_preview(&p);
                    Msg::Preview(p, preview)
                });
            }
        }
    }

    /// جست‌وجوی زنده: کمی بعد از آخرین حرف، زیرپوشه‌ها هم گشته می‌شوند
    fn live_search(&mut self) {
        let now = self.ctx.input(|i| i.time);
        for pane in 0..self.panes.len() {
            let tab = self.panes[pane].tab_mut();
            let Some(at) = tab.search_at else { continue };
            if now < at {
                self.ctx.request_repaint_after(std::time::Duration::from_secs_f64(at - now));
                continue;
            }
            tab.search_at = None;
            let query = tab.filter.trim().to_owned();
            if tab.path.is_none() {
                continue;
            }
            if query.chars().count() >= 2 {
                tab.special = Some(Special::Search(query));
            } else if matches!(tab.special, Some(Special::Search(_))) {
                tab.special = None;
            } else {
                continue;
            }
            tab.selected.clear();
            self.reload(pane);
        }
    }

    fn remember(&mut self) {
        self.set.tabs = self.panes[0].tabs.iter().filter_map(|t| t.path.clone()).collect();
        let now = self.set.serialize();
        // هنگام کشیدن اسلایدر روی دیسک نمی‌نویسیم
        if now != self.saved && !self.ctx.input(|i| i.pointer.any_down()) {
            self.set.save();
            self.saved = now;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive();
        self.dropped_from_outside();
        self.live_search();
        if self.decorated != Some(!self.set.titlebar) {
            self.decorated = Some(!self.set.titlebar);
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!self.set.titlebar));
        }
        self.update_views();
        let mut actions = Vec::new();
        self.shortcuts(&mut actions);
        self.draw(ui, &mut actions);
        for action in actions {
            self.apply(action);
        }
        self.update_views();
        self.update_preview();
        if self.applied_font != self.set.font_file {
            self.applied_font = self.set.font_file.clone();
            load_fonts(&self.ctx, &self.applied_font);
        }
        self.remember();
        if !self.jobs.is_empty() {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

pub(crate) fn app_icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/fm.png")).map(|i| i.into_rgba8()).unwrap_or_default();
    egui::IconData { width: image.width(), height: image.height(), rgba: image.into_raw() }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match args.first().map(String::as_str) {
        Some("--dock") => return dock::run(),
        Some("--search") => return search::run(),
        Some("--island") => return island::run(),
        Some(command @ ("--enable" | "--quit" | "--cleanup")) => {
            setup::command(command, &args[1..]);
            return Ok(());
        }
        Some("--tasks") => return tasks::run(),
        Some("--clean") => return cleaner::run(),
        Some("--downloads") => return downloads::run(args[1..].to_vec()),
        Some("--watch-dock") => {
            if let Some(pid) = args.get(1).and_then(|p| p.parse().ok()) {
                win::watch(pid);
            }
            return Ok(());
        }
        Some("--show-taskbar") => {
            win::taskbar(true);
            return Ok(());
        }
        _ => {}
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_decorations(!Settings::load().titlebar).with_title("FM").with_inner_size([1150.0, 720.0]).with_min_inner_size([640.0, 420.0]).with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native("FM", options, Box::new(|cc| Ok(Box::new(App::new(cc.egui_ctx.clone())))))
}
