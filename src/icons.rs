//! آیکون‌ها با خط و شکل رسم می‌شوند؛ به فونت وابسته نیستند و حجمی ندارند.
use crate::lucide;
use eframe::egui::{Context, Id, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Folder, File, Image, Video, Music, Archive, Code, Doc, App,
    Back, Forward, Up, Refresh, Plus, Close, Search, Home, Desktop, Download, Drive, Pin,
    Grid, List, Split, Preview, Settings, Trash, Copy, Cut, Paste, NewFolder, NewFile, Sidebar, Command, Undo,
    Cloud, Network, ChevronDown, ChevronRight, Minimize, Maximize, Restore, Filter, Sort, Tasks, Palette, Tab, Keyboard, Info, Wrench,
    Terminal, Edit, Tag, Menu, Pause, Play, PlusCircle, Share,
}

pub fn for_file(ext: &str) -> (Icon, Color32) {
    let rgb = Color32::from_rgb;
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "heic" => (Icon::Image, rgb(167, 139, 250)),
        "mp4" | "mkv" | "avi" | "mov" | "webm" => (Icon::Video, rgb(244, 114, 182)),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" => (Icon::Music, rgb(45, 212, 191)),
        "zip" | "7z" | "rar" | "tar" | "gz" | "iso" => (Icon::Archive, rgb(251, 146, 60)),
        "rs" | "py" | "java" | "c" | "cpp" | "h" | "js" | "ts" | "html" | "css" | "json" | "toml" | "m" => (Icon::Code, rgb(74, 222, 128)),
        "pdf" => (Icon::Doc, rgb(248, 113, 113)),
        "doc" | "docx" | "txt" | "md" => (Icon::Doc, rgb(96, 165, 250)),
        "xls" | "xlsx" | "csv" => (Icon::Doc, rgb(52, 211, 153)),
        "exe" | "msi" | "bat" | "cmd" | "lnk" => (Icon::App, rgb(148, 163, 184)),
        _ => (Icon::File, rgb(160, 168, 184)),
    }
}

/// ضخامت خط آیکون‌ها (از تنظیمات)
fn weight(p: &Painter) -> f32 {
    p.ctx().data(|d| d.get_temp::<f32>(Id::unique("stroke")).unwrap_or(1.0))
}

pub fn style(ctx: &Context, outline: bool, stroke: f32) {
    ctx.data_mut(|d| {
        d.insert_temp(Id::unique("outline"), outline);
        d.insert_temp(Id::unique("stroke"), stroke);
    });
}

fn lines(icon: Icon) -> lucide::Lines {
    match icon {
        Icon::Folder => lucide::FOLDER,
        Icon::File => lucide::FILE,
        Icon::Image => lucide::IMAGE,
        Icon::Video => lucide::VIDEO,
        Icon::Music => lucide::MUSIC,
        Icon::Archive => lucide::ARCHIVE,
        Icon::Code => lucide::CODE,
        Icon::Doc => lucide::DOC,
        Icon::App => lucide::APP,
        Icon::Back => lucide::BACK,
        Icon::Forward => lucide::FORWARD,
        Icon::Up => lucide::UP,
        Icon::Refresh => lucide::REFRESH,
        Icon::Plus => lucide::PLUS,
        Icon::Close => lucide::CLOSE,
        Icon::Search => lucide::SEARCH,
        Icon::Home => lucide::HOME,
        Icon::Desktop => lucide::DESKTOP,
        Icon::Download => lucide::DOWNLOAD,
        Icon::Drive => lucide::DRIVE,
        Icon::Pin => lucide::PIN,
        Icon::Grid => lucide::GRID,
        Icon::List => lucide::LIST,
        Icon::Split => lucide::SPLIT,
        Icon::Preview => lucide::PREVIEW,
        Icon::Settings => lucide::SETTINGS,
        Icon::Trash => lucide::TRASH,
        Icon::Copy => lucide::COPY,
        Icon::Cut => lucide::CUT,
        Icon::Paste => lucide::PASTE,
        Icon::NewFolder => lucide::NEWFOLDER,
        Icon::NewFile => lucide::NEWFILE,
        Icon::Sidebar => lucide::SIDEBAR,
        Icon::Command => lucide::COMMAND,
        Icon::Undo => lucide::UNDO,
        Icon::Cloud => lucide::CLOUD,
        Icon::Network => lucide::NETWORK,
        Icon::ChevronDown => lucide::CHEVRONDOWN,
        Icon::ChevronRight => lucide::CHEVRONRIGHT,
        Icon::Minimize => lucide::MINIMIZE,
        Icon::Maximize => lucide::MAXIMIZE,
        Icon::Restore => lucide::RESTORE,
        Icon::Filter => lucide::FILTER,
        Icon::Sort => lucide::SORT,
        Icon::Tasks => lucide::TASKS,
        Icon::Palette => lucide::PALETTE,
        Icon::Tab => lucide::TAB,
        Icon::Keyboard => lucide::KEYBOARD,
        Icon::Info => lucide::INFO,
        Icon::Wrench => lucide::WRENCH,
        Icon::Terminal => lucide::TERMINAL,
        Icon::Edit => lucide::EDIT,
        Icon::Tag => lucide::TAG,
        Icon::Menu => lucide::MENU,
        Icon::Pause => lucide::PAUSE,
        Icon::Play => lucide::PLAY,
        Icon::PlusCircle => lucide::PLUSCIRCLE,
        Icon::Share => lucide::SHARE,
    }
}

pub fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), vec2(s, s));
    // پوشه‌ی توپر، مگر آنکه «آیکون خطی» انتخاب شده باشد
    if icon == Icon::Folder && !p.ctx().data(|d| d.get_temp::<bool>(Id::unique("outline")).unwrap_or(false)) {
        let at = |x: f32, y: f32| pos2(r.left() + x * s / 16.0, r.top() + y * s / 16.0);
        let radius = CornerRadius::same((s / 10.0) as u8);
        p.rect_filled(Rect::from_min_max(at(1.0, 2.5), at(7.5, 7.0)), radius, color.gamma_multiply(0.75));
        p.rect_filled(Rect::from_min_max(at(1.0, 4.5), at(15.0, 13.5)), radius, color);
        return;
    }
    // شبکه‌ی ۲۴×۲۴ آیکون‌های Lucide
    let stroke = Stroke::new((s * 1.6 / 24.0).max(1.1) * weight(p), color);
    for line in lines(icon) {
        let mut points: Vec<Pos2> = line.iter().map(|&(x, y)| pos2(r.left() + x * s / 24.0, r.top() + y * s / 24.0)).collect();
        let closed = points.len() > 3 && line.first() == line.last();
        if closed {
            points.pop();
            p.add(Shape::closed_line(points, stroke));
        } else if points.len() == 2 && points[0].distance(points[1]) < 0.5 {
            // نقطه
            p.circle_filled(points[0], stroke.width * 0.7, color);
        } else {
            p.add(Shape::line(points, stroke));
        }
    }
}
