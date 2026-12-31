//! فایل‌های فشرده مثل پوشه: مرور و استخراج zip، 7z، tar و tar.gz.
use crate::fs_ops::{self, Entry, Progress};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Zip,
    SevenZ,
    Tar,
    TarGz,
}

/// RAR را خود FM نمی‌خواند؛ استخراج با tar.exe ویندوز ۱۱ انجام می‌شود.
pub fn is_rar(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rar"))
}

#[cfg(windows)]
pub fn extract_rar(archive: &Path, dir: &Path) -> io::Result<PathBuf> {
    use std::os::windows::process::CommandExt;
    let stem = archive.file_stem().map_or_else(|| "rar".into(), |s| s.to_string_lossy().into_owned());
    let mut out = dir.join(&stem);
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{stem} ({n})"));
        n += 1;
    }
    std::fs::create_dir(&out)?;
    let tar = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join("tar.exe");
    // bsdtar مسیرهای دارای «..» را خودش رد می‌کند
    let status = std::process::Command::new(tar).arg("-xf").arg(archive).arg("-C").arg(&out).creation_flags(0x0800_0000).status()?;
    if status.success() {
        Ok(out)
    } else {
        let _ = std::fs::remove_dir(&out);
        Err(io::Error::other(format!("Windows could not extract this RAR; partial files may be in {}", out.display())))
    }
}

#[cfg(not(windows))]
pub fn extract_rar(_: &Path, _: &Path) -> io::Result<PathBuf> {
    Err(io::Error::other("RAR needs Windows 11"))
}

pub fn kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name.ends_with(".zip") {
        Some(Kind::Zip)
    } else if name.ends_with(".7z") {
        Some(Kind::SevenZ)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Some(Kind::TarGz)
    } else if name.ends_with(".tar") {
        Some(Kind::Tar)
    } else {
        None
    }
}

/// اگر مسیر داخل یک آرشیو باشد: (فایل آرشیو، مسیر داخلی).
pub fn split(path: &Path) -> Option<(PathBuf, String)> {
    for a in path.ancestors() {
        if kind(a).is_some() && a.is_file() {
            let inner = path.strip_prefix(a).ok()?;
            let inner: Vec<_> = inner.components().map(|c| c.as_os_str().to_string_lossy()).collect();
            return Some((a.to_owned(), inner.join("/")));
        }
    }
    None
}

/// مسیر امن داخل آرشیو؛ `..` و مسیر مطلق رد می‌شوند.
fn clean(name: &str) -> Option<String> {
    let name = name.replace('\\', "/");
    let mut parts = Vec::new();
    for c in Path::new(&name).components() {
        match c {
            Component::Normal(p) => {
                let p = p.to_str()?;
                if p.contains(':') {
                    return None;
                }
                parts.push(p);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

struct Item {
    name: String,
    is_dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

fn other(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

/// روی هر عضو صدا زده می‌شود؛ خواننده فقط برای فایل‌ها معنی دارد.
fn each(archive: &Path, visit: &mut dyn FnMut(Item, &mut dyn Read) -> io::Result<()>) -> io::Result<()> {
    let kind = kind(archive).ok_or_else(|| other("unsupported archive"))?;
    match kind {
        Kind::Zip => {
            let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
            for i in 0..zip.len() {
                let mut f = zip.by_index(i)?;
                let Some(name) = clean(f.name()) else { continue };
                let item = Item { name, is_dir: f.is_dir(), size: f.size(), modified: None };
                visit(item, &mut f)?;
            }
        }
        Kind::SevenZ => {
            let mut reader = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty()).map_err(other)?;
            let mut failure = None;
            reader
                .for_each_entries(|e, data| {
                    let Some(name) = clean(e.name()) else { return Ok(true) };
                    let item = Item { name, is_dir: e.is_directory(), size: e.size(), modified: None };
                    match visit(item, data).and_then(|()| io::copy(data, &mut io::sink()).map(drop)) {
                        Ok(()) => Ok(true),
                        Err(err) => {
                            failure = Some(err);
                            Ok(false)
                        }
                    }
                })
                .map_err(other)?;
            if let Some(e) = failure {
                return Err(e);
            }
        }
        Kind::Tar | Kind::TarGz => {
            let file = fs::File::open(archive)?;
            let input: Box<dyn Read> = if kind == Kind::TarGz { Box::new(flate2::read::GzDecoder::new(file)) } else { Box::new(file) };
            let mut tar = tar::Archive::new(input);
            for entry in tar.entries()? {
                let mut f = entry?;
                let t = f.header().entry_type();
                if !(t.is_file() || t.is_dir()) {
                    continue; // میانبرها را نمی‌سازیم
                }
                let Some(name) = clean(&f.path()?.to_string_lossy()) else { continue };
                let modified = f.header().mtime().ok().map(|s| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s));
                let item = Item { name, is_dir: t.is_dir(), size: f.size(), modified };
                visit(item, &mut f)?;
            }
        }
    }
    Ok(())
}

pub fn list(archive: &Path, inner: &str) -> io::Result<Vec<Entry>> {
    let prefix = if inner.is_empty() { String::new() } else { format!("{inner}/") };
    let mut found: BTreeMap<String, (bool, u64, Option<SystemTime>)> = BTreeMap::new();
    each(archive, &mut |item, _| {
        if let Some(rest) = item.name.strip_prefix(&prefix) {
            match rest.split_once('/') {
                Some((dir, _)) => found.entry(dir.into()).or_insert((true, 0, None)).0 = true,
                None => {
                    let slot = found.entry(rest.into()).or_insert((item.is_dir, 0, item.modified));
                    *slot = (item.is_dir || slot.0, item.size, item.modified);
                }
            }
        }
        Ok(())
    })?;
    Ok(found
        .into_iter()
        .map(|(name, (is_dir, size, modified))| Entry {
            path: archive.join(format!("{prefix}{name}")),
            hidden: false,
            size: if is_dir { 0 } else { size },
            name,
            is_dir,
            modified,
        })
        .collect())
}

/// `inner` خالی یعنی همه‌ی آرشیو. مسیر ساخته‌شده را برمی‌گرداند و روی چیزی نمی‌نویسد.
pub fn extract(archive: &Path, inner: &str, dir: &Path, progress: &mut Progress) -> io::Result<PathBuf> {
    let name = match inner.rsplit('/').next() {
        Some(last) if !last.is_empty() => last.to_owned(),
        _ => {
            let n = archive.file_name().ok_or_else(|| other("bad name"))?.to_string_lossy().into_owned();
            let stem = archive.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(n);
            stem.strip_suffix(".tar").unwrap_or(&stem).to_owned()
        }
    };
    let target = fs_ops::free_name(&dir.join(name));
    let prefix = format!("{inner}/");
    let mut wrote = false;
    each(archive, &mut |item, data| {
        let out = if inner.is_empty() {
            target.join(&item.name)
        } else if item.name == inner {
            target.clone()
        } else if let Some(rest) = item.name.strip_prefix(&prefix) {
            target.join(rest)
        } else {
            return Ok(());
        };
        if item.is_dir {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = fs::File::options().write(true).create_new(true).open(&out)?;
            fs_ops::pump(data, &mut file, progress)?;
        }
        wrote = true;
        Ok(())
    })?;
    if !wrote {
        fs::create_dir(&target)?;
    }
    Ok(target)
}

pub fn create_7z(paths: &[PathBuf], dir: &Path, progress: &mut Progress) -> io::Result<PathBuf> {
    let first = paths.first().ok_or_else(|| other("nothing selected"))?;
    let stem = first.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
    let target = fs_ops::free_name(&dir.join(format!("{stem}.7z")));
    let result = (|| -> io::Result<()> {
        let mut writer = sevenz_rust2::ArchiveWriter::create(&target).map_err(other)?;
        for root in paths {
            let base = root.parent().unwrap_or(root);
            for p in fs_ops::tree(root)? {
                if p == target {
                    continue;
                }
                let name = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                let is_dir = p.is_dir();
                let entry = sevenz_rust2::ArchiveEntry::from_path(&p, name);
                let file = (!is_dir).then(|| fs::File::open(&p)).transpose()?;
                let size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
                writer.push_archive_entry(entry, file).map_err(other)?;
                if !progress(size) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
            }
        }
        writer.finish()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&target);
        return Err(e);
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_names_are_rejected() {
        for bad in ["../x", "a/../../x", "/etc/passwd", "C:\\x", ""] {
            assert!(clean(bad).is_none(), "{bad}");
        }
        assert_eq!(clean("./a\\b").as_deref(), Some("a/b"));
    }

    #[test]
    fn browse_and_extract() {
        let d = std::env::temp_dir().join(format!("fm-arc-{}", std::process::id()));
        fs::create_dir_all(d.join("src/sub")).unwrap();
        fs::write(d.join("src/sub/نامه.txt"), "سلام").unwrap();
        let mut go = |_| true;
        let seven = create_7z(&[d.join("src")], &d, &mut go).unwrap();
        let zip = fs_ops::zip_create(&[d.join("src")], &d, &mut go).unwrap();
        for a in [seven, zip] {
            let top = list(&a, "").unwrap();
            assert!(top.len() == 1 && top[0].is_dir && top[0].name == "src");
            assert_eq!(split(&a.join("src/sub")), Some((a.clone(), "src/sub".into())));
            let out = extract(&a, "src/sub", &d, &mut go).unwrap();
            assert_eq!(fs::read_to_string(out.join("نامه.txt")).unwrap(), "سلام");
        }
    }
}
