//! کارهای روی دیسک. هیچ عملیاتی فایل موجود را بازنویسی نمی‌کند.
use std::{
    collections::{BTreeMap, hash_map::DefaultHasher},
    fs,
    hash::Hasher,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// با تعداد بایت‌های تازه‌پردازش‌شده صدا زده می‌شود؛ `false` یعنی کاربر لغو کرد.
pub type Progress<'a> = dyn FnMut(u64) -> bool + 'a;

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
}

impl Entry {
    pub fn ext(&self) -> String {
        if self.is_dir {
            return String::new();
        }
        self.path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
    }
}

#[cfg(windows)]
fn is_hidden(_name: &str, meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x6 != 0 // HIDDEN | SYSTEM
}

#[cfg(not(windows))]
fn is_hidden(name: &str, _meta: &fs::Metadata) -> bool {
    name.starts_with('.')
}

fn entry(item: &fs::DirEntry) -> Option<Entry> {
    let meta = item.metadata().ok()?;
    let name = item.file_name().to_string_lossy().into_owned();
    let path = item.path();
    let is_dir = meta.is_dir() || (meta.file_type().is_symlink() && path.is_dir());
    Some(Entry {
        hidden: is_hidden(&name, &meta),
        name,
        path,
        is_dir,
        size: if is_dir { 0 } else { meta.len() },
        modified: meta.modified().ok(),
    })
}

pub fn list(dir: &Path) -> io::Result<Vec<Entry>> {
    Ok(fs::read_dir(dir)?.flatten().filter_map(|i| entry(&i)).collect())
}

/// پیمایش درخت بدون دنبال کردن میانبرها. `visit` با `false` کار را متوقف می‌کند.
fn walk(root: &Path, visit: &mut dyn FnMut(Entry) -> bool) -> bool {
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(items) = fs::read_dir(&dir) else { continue };
        for item in items.flatten() {
            let real_dir = item.file_type().is_ok_and(|t| t.is_dir());
            let Some(e) = entry(&item) else { continue };
            if real_dir {
                stack.push(e.path.clone());
            }
            if !visit(e) {
                return false;
            }
        }
    }
    true
}

/// همه‌ی کلمه‌ها باید در نام باشند؛ `ext:tar.gz` پسوند را می‌گیرد.
pub struct Query {
    words: Vec<String>,
    exts: Vec<String>,
}

impl Query {
    pub fn new(text: &str) -> Self {
        let (mut words, mut exts) = (vec![], vec![]);
        for word in text.to_lowercase().split_whitespace() {
            match word.strip_prefix("ext:") {
                Some(e) if !e.is_empty() => exts.push(format!(".{}", e.trim_start_matches('.'))),
                _ => words.push(word.to_owned()),
            }
        }
        Query { words, exts }
    }

    pub fn matches(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.words.iter().all(|w| name.contains(w)) && (self.exts.is_empty() || self.exts.iter().any(|e| name.ends_with(e)))
    }
}

pub fn search(root: &Path, query: &str, limit: usize, alive: &dyn Fn() -> bool) -> Vec<Entry> {
    let query = Query::new(query);
    let mut out = Vec::new();
    walk(root, &mut |e| {
        if query.matches(&e.name) {
            out.push(e);
        }
        out.len() < limit && alive()
    });
    out
}

/// حجم هر مورد داخل پوشه (برای پوشه‌ها مجموع همه‌ی فایل‌ها).
pub fn sizes(dir: &Path, alive: &dyn Fn() -> bool) -> io::Result<Vec<Entry>> {
    let mut items = list(dir)?;
    for item in items.iter_mut().filter(|e| e.is_dir) {
        let is_link = fs::symlink_metadata(&item.path).is_ok_and(|m| m.file_type().is_symlink());
        if !is_link {
            let mut total = 0;
            walk(&item.path, &mut |e| {
                total += e.size;
                alive()
            });
            item.size = total;
        }
    }
    items.sort_by_key(|e| std::cmp::Reverse(e.size));
    Ok(items)
}

fn hash_file(path: &Path, alive: &dyn Fn() -> bool) -> io::Result<u64> {
    let mut file = fs::File::open(path)?;
    let mut hasher = DefaultHasher::new();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 || !alive() {
            return Ok(hasher.finish());
        }
        hasher.write(&buf[..n]);
    }
}

/// فایل‌های با اندازه و محتوای یکسان، پشت سر هم.
pub fn duplicates(root: &Path, alive: &dyn Fn() -> bool) -> Vec<Entry> {
    let mut by_size: BTreeMap<u64, Vec<Entry>> = BTreeMap::new();
    walk(root, &mut |e| {
        let is_file = fs::symlink_metadata(&e.path).is_ok_and(|m| m.is_file());
        if is_file && e.size > 0 {
            by_size.entry(e.size).or_default().push(e);
        }
        alive()
    });
    let mut out = Vec::new();
    for group in by_size.into_values().rev().filter(|g| g.len() > 1) {
        let mut by_hash: BTreeMap<u64, Vec<Entry>> = BTreeMap::new();
        for e in group {
            if !alive() {
                return out;
            }
            if let Ok(h) = hash_file(&e.path, alive) {
                by_hash.entry(h).or_default().push(e);
            }
        }
        out.extend(by_hash.into_values().filter(|g| g.len() > 1).flatten());
    }
    out
}

pub fn total_size(paths: &[PathBuf]) -> u64 {
    let mut total = 0;
    for p in paths {
        match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => {
                walk(p, &mut |e| {
                    total += e.size;
                    true
                });
            }
            Ok(m) => total += m.len(),
            Err(_) => {}
        }
    }
    total
}

pub fn valid_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// اگر مقصد وجود داشت، «name (2).ext» و ... می‌سازد.
pub fn free_name(target: &Path) -> PathBuf {
    if !exists(target) {
        return target.to_owned();
    }
    let part = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned());
    let (stem, ext) = if target.is_dir() {
        (part(target.file_name()), None)
    } else {
        (part(target.file_stem()), part(target.extension()))
    };
    let stem = stem.unwrap_or_default();
    (2..)
        .map(|i| match &ext {
            Some(ext) => target.with_file_name(format!("{stem} ({i}).{ext}")),
            None => target.with_file_name(format!("{stem} ({i})")),
        })
        .find(|p| !exists(p))
        .expect("infinite range")
}

fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "cancelled")
}

pub fn pump(input: &mut dyn Read, output: &mut dyn Write, progress: &mut Progress) -> io::Result<()> {
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        output.write_all(&buf[..n])?;
        if !progress(n as u64) {
            return Err(cancelled());
        }
    }
}

/// `made` می‌گوید خود ما مقصد را ساخته‌ایم (تا فقط همان را در خطا پاک کنیم).
fn copy_tree(src: &Path, dst: &Path, progress: &mut Progress, made: &mut bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::other(format!("link not copied: {}", src.display())));
    }
    if meta.is_dir() {
        fs::create_dir(dst)?;
        *made = true;
        for item in fs::read_dir(src)? {
            let item = item?;
            copy_tree(&item.path(), &dst.join(item.file_name()), progress, made)?;
        }
    } else {
        let mut input = fs::File::open(src)?;
        let mut output = fs::File::options().write(true).create_new(true).open(dst)?;
        *made = true;
        pump(&mut input, &mut output, progress)?;
        if let Ok(time) = meta.modified() {
            output.set_modified(time)?;
        }
    }
    Ok(())
}

pub fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// کپی یا انتقال به داخل `dir`؛ مسیر ساخته‌شده را برمی‌گرداند.
pub fn transfer(src: &Path, dir: &Path, moving: bool, progress: &mut Progress) -> io::Result<Option<PathBuf>> {
    let name = src.file_name().ok_or_else(|| io::Error::other("cannot copy a drive root"))?;
    let real_src = fs::canonicalize(src)?;
    if src.is_dir() && fs::canonicalize(dir)?.starts_with(&real_src) {
        return Err(io::Error::other("destination is inside the source folder"));
    }
    if moving && src.parent() == Some(dir) {
        return Ok(None);
    }
    let dst = free_name(&dir.join(name));
    if moving && fs::rename(src, &dst).is_ok() {
        return Ok(Some(dst));
    }
    let mut made = false;
    if let Err(e) = copy_tree(src, &dst, progress, &mut made) {
        if made {
            let _ = remove(&dst); // کپی نیمه‌کاره را نگه نمی‌داریم
        }
        return Err(e);
    }
    if moving {
        remove(src)?; // فقط بعد از کپی کامل
    }
    Ok(Some(dst))
}

/// برگرداندن انتقال/تغییر نام؛ روی چیزی نمی‌نویسد.
pub fn move_back(from: &Path, to: &Path) -> io::Result<()> {
    let case_only = from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
    if exists(to) && !case_only {
        return Err(io::Error::other(format!("already exists: {}", to.display())));
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let mut made = false;
    copy_tree(from, to, &mut |_| true, &mut made)?;
    remove(from)
}

pub fn rename(src: &Path, new_name: &str) -> io::Result<PathBuf> {
    if !valid_name(new_name) {
        return Err(io::Error::other("invalid name"));
    }
    let dst = src.with_file_name(new_name.trim());
    move_back(src, &dst)?;
    Ok(dst)
}

/// الگوی تغییر نام گروهی: {name} نام قبلی، {n} شماره. پسوند حفظ می‌شود.
pub fn batch_names(paths: &[PathBuf], pattern: &str, find: &str, replace: &str) -> Vec<String> {
    let width = paths.len().to_string().len();
    paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let is_dir = p.is_dir();
            let whole = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let stem = match p.file_stem() {
                Some(s) if !is_dir => s.to_string_lossy().into_owned(),
                _ => whole,
            };
            let stem = if find.is_empty() { stem } else { stem.replace(find, replace) };
            let new = pattern.replace("{name}", &stem).replace("{n}", &format!("{:0width$}", i + 1));
            match p.extension() {
                Some(e) if !is_dir => format!("{new}.{}", e.to_string_lossy()),
                _ => new,
            }
        })
        .collect()
}

pub fn zip_create(paths: &[PathBuf], dir: &Path, progress: &mut Progress) -> io::Result<PathBuf> {
    let first = paths.first().ok_or_else(|| io::Error::other("nothing selected"))?;
    let stem = first.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
    let target = free_name(&dir.join(format!("{stem}.zip")));
    let file = fs::File::options().write(true).create_new(true).open(&target)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().large_file(true);
    let result = (|| -> io::Result<()> {
        for root in paths {
            let base = root.parent().unwrap_or(root);
            let mut all = vec![root.clone()];
            if fs::symlink_metadata(root)?.is_dir() {
                walk(root, &mut |e| {
                    all.push(e.path);
                    true
                });
            }
            for p in all {
                let meta = fs::symlink_metadata(&p)?;
                let name = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                if p == target || meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    zip.add_directory(name, options)?;
                } else {
                    zip.start_file(name, options)?;
                    pump(&mut fs::File::open(&p)?, &mut zip, progress)?;
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = result.and_then(|()| zip.finish().map(drop).map_err(Into::into)) {
        let _ = fs::remove_file(&target);
        return Err(e);
    }
    Ok(target)
}

/// خود مسیر و همه‌ی زیرمجموعه‌اش (بدون میانبرها)، والد قبل از فرزند.
pub fn tree(root: &Path) -> io::Result<Vec<PathBuf>> {
    let meta = fs::symlink_metadata(root)?;
    if meta.file_type().is_symlink() {
        return Ok(vec![]);
    }
    let mut all = vec![root.to_owned()];
    if meta.is_dir() {
        walk(root, &mut |e| {
            if fs::symlink_metadata(&e.path).is_ok_and(|m| !m.file_type().is_symlink()) {
                all.push(e.path);
            }
            true
        });
    }
    Ok(all)
}

pub fn stat(path: &Path) -> Option<Entry> {
    let meta = fs::metadata(path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some(Entry {
        hidden: false,
        is_dir: meta.is_dir(),
        size: if meta.is_dir() { 0 } else { meta.len() },
        modified: meta.modified().ok(),
        path: path.to_owned(),
        name,
    })
}

/// (فضای آزاد، کل)
#[cfg(windows)]
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: رشته با صفر تمام می‌شود و اشاره‌گرها معتبرند.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut())
    };
    (ok != 0).then_some((free, total))
}

#[cfg(not(windows))]
pub fn disk_space(_path: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fm-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn go(_: u64) -> bool {
        true
    }

    #[test]
    fn copy_never_overwrites() {
        let d = temp("copy");
        fs::write(d.join("a.txt"), "one").unwrap();
        transfer(&d.join("a.txt"), &d, false, &mut go).unwrap();
        assert_eq!(fs::read_to_string(d.join("a (2).txt")).unwrap(), "one");
        assert!(rename(&d.join("a (2).txt"), "a.txt").is_err());
    }

    #[test]
    fn cancel_leaves_no_partial_copy() {
        let d = temp("cancel");
        fs::create_dir(d.join("out")).unwrap();
        fs::write(d.join("big"), vec![1u8; 1_000_000]).unwrap();
        assert!(transfer(&d.join("big"), &d.join("out"), false, &mut |_| false).is_err());
        assert!(d.join("big").exists() && !d.join("out/big").exists());
    }

    #[test]
    fn move_and_self_copy_guard() {
        let d = temp("move");
        fs::create_dir_all(d.join("src/sub")).unwrap();
        fs::create_dir(d.join("dst")).unwrap();
        fs::write(d.join("src/sub/f"), "x").unwrap();
        assert!(transfer(&d.join("src"), &d.join("src/sub"), false, &mut go).is_err());
        transfer(&d.join("src"), &d.join("dst"), true, &mut go).unwrap();
        assert!(!d.join("src").exists() && d.join("dst/src/sub/f").exists());
    }

    #[test]
    fn zip_roundtrip_search_sizes_duplicates() {
        let d = temp("zip");
        fs::create_dir(d.join("docs")).unwrap();
        fs::write(d.join("docs/گزارش.txt"), "سلام").unwrap();
        fs::write(d.join("docs/copy.txt"), "سلام").unwrap();
        let z = zip_create(&[d.join("docs")], &d, &mut go).unwrap();
        let out = crate::archive::extract(&z, "", &d, &mut go).unwrap();
        assert_eq!(fs::read_to_string(out.join("docs/گزارش.txt")).unwrap(), "سلام");
        assert_eq!(search(&d, "گزارش", 10, &|| true).len(), 2);
        assert_eq!(duplicates(&d.join("docs"), &|| true).len(), 2);
        let s = sizes(&d, &|| true).unwrap();
        assert!(s.iter().any(|e| e.name == "docs" && e.size == 16));
    }

    #[test]
    fn batch_rename_names() {
        let p = [PathBuf::from("IMG_1.jpg"), PathBuf::from("IMG_2.jpg")];
        assert_eq!(batch_names(&p, "trip-{n}", "", ""), ["trip-1.jpg", "trip-2.jpg"]);
        assert_eq!(batch_names(&p, "{name}", "IMG_", "p"), ["p1.jpg", "p2.jpg"]);
    }
}
