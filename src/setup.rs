//! دستورهایی که نصب‌کننده صدا می‌زند، و روشن و خاموش کردن Dock و Island.
use crate::{
    dock, downloads, tasks, island, search, shared, sys, win,
    winshell::{self, Change},
};
use std::time::Duration;

/// Dock را همین حالا روشن یا خاموش می‌کند؛ نیازی به حذف دستی نیست.
pub fn dock(on: bool) {
    dock::autostart(Some(on));
    if on {
        let _ = shared::launch(&["--dock"]);
    } else {
        // خودش هنگام بسته شدن Taskbar را برمی‌گرداند
        sys::close_window(dock::TITLE);
    }
}

pub fn island(on: bool) {
    sys::autostart("FMIsland", "--island", Some(on));
    if on {
        let _ = shared::launch(&["--island"]);
    } else {
        sys::close_window(island::TITLE);
    }
}

fn quit() {
    for title in [dock::TITLE, island::TITLE, search::TITLE, "FM", downloads::TITLE, tasks::TITLE] {
        sys::close_window(title);
    }
    // فرصت برای ذخیره و آزاد شدن فایل اجرایی
    std::thread::sleep(Duration::from_millis(1500));
}

pub fn command(command: &str, rest: &[String]) {
    match command {
        "--enable" => {
            for part in rest {
                match part.as_str() {
                    "menu" => drop(winshell::apply(Change::AddMenu)),
                    "default" => drop(winshell::apply(Change::MakeDefault)),
                    "dock" => dock(true),
                    "island" => island(true),
                    _ => {}
                }
            }
        }
        "--quit" => quit(),
        "--cleanup" => {
            dock::autostart(Some(false));
            sys::autostart("FMIsland", "--island", Some(false));
            quit();
            win::taskbar(true);
            let _ = winshell::apply(Change::RemoveMenu);
        }
        _ => {}
    }
}
