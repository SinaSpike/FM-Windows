//! اتصال به ویندوز: منوی راست‌کلیک پوشه و «مدیر فایل پیش‌فرض». فقط در HKCU و قابل برگشت.
#[derive(Clone, Copy)]
pub enum Change {
    AddMenu,
    MakeDefault,
    RestoreExplorer,
    RemoveMenu,
}

#[cfg(windows)]
pub fn apply(change: Change) -> Result<(), String> {
    use crate::sys::reg;
    const ROOTS: [&str; 2] = [r"Software\Classes\Directory\shell", r"Software\Classes\Drive\shell"];
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let command = format!("\"{}\" \"%1\"", exe.display());
    for root in ROOTS {
        let key = format!(r"{root}\FM");
        match change {
            Change::AddMenu | Change::MakeDefault => {
                reg::set(&key, "", "Open in FM")?;
                reg::set(&format!(r"{key}\command"), "", &command)?;
                if matches!(change, Change::MakeDefault) {
                    reg::set(root, "", "FM")?;
                }
            }
            Change::RestoreExplorer => reg::delete_value(root, ""),
            Change::RemoveMenu => {
                reg::delete_value(root, "");
                reg::delete_tree(&key);
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn apply(_change: Change) -> Result<(), String> {
    Err("Windows only".into())
}

/// وضعیت Git فایل‌های یک پوشه: نام → حرف وضعیت.
pub fn git_status(dir: &std::path::Path) -> std::collections::HashMap<String, char> {
    let run = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        // fsmonitor خاموش، تا تنظیمات مخزن برنامه‌ای اجرا نکند
        command.args(["-c", "core.fsmonitor=false", "-c", "core.quotepath=false", "--no-optional-locks", "-C"]).arg(dir).args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command.output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let mut out = std::collections::HashMap::new();
    let Some(prefix) = run(&["rev-parse", "--show-prefix"]) else { return out };
    let Some(status) = run(&["status", "--porcelain", "-z", "--no-renames", "--", "."]) else { return out };
    let prefix = prefix.trim_end_matches(['\r', '\n']);
    for record in status.split('\0').filter(|r| r.len() > 3) {
        let code = &record[..2];
        let Some(rest) = record[3..].strip_prefix(prefix) else { continue };
        let (name, nested) = match rest.split_once('/') {
            Some((n, _)) => (n, true),
            None => (rest, false),
        };
        let letter = if code == "??" { '?' } else { code.trim().chars().next().unwrap_or('M') };
        out.entry(name.to_owned()).or_insert(if nested && letter != '?' { 'M' } else { letter });
    }
    out
}

/// پوشه‌های ابری و توزیع‌های WSL برای نوار کناری
pub fn cloud_folders() -> Vec<(bool, String, std::path::PathBuf)> {
    let mut out: Vec<(bool, String, std::path::PathBuf)> = vec![];
    let mut add = |linux: bool, name: String, path: std::path::PathBuf| {
        if !out.iter().any(|o| o.2 == path) {
            out.push((linux, name, path));
        }
    };
    for (var, name) in [("OneDriveConsumer", "OneDrive - Personal"), ("OneDriveCommercial", "OneDrive - Work"), ("OneDrive", "OneDrive")] {
        if let Some(path) = std::env::var_os(var).map(std::path::PathBuf::from).filter(|p| p.is_dir()) {
            add(false, name.into(), path);
        }
    }
    if let Some(home) = dirs::home_dir() {
        for name in ["Dropbox", "Google Drive", "iCloudDrive"] {
            if home.join(name).is_dir() {
                add(false, name.into(), home.join(name));
            }
        }
    }
    #[cfg(windows)]
    {
        use crate::sys::reg::{Hive, get, subkeys};
        let lxss = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
        for key in subkeys(Hive::User, lxss) {
            if let Some(name) = get(Hive::User, &format!(r"{lxss}\{key}"), "DistributionName") {
                let path = std::path::PathBuf::from(format!(r"\\wsl.localhost\{name}"));
                add(true, name, path);
            }
        }
    }
    out
}
