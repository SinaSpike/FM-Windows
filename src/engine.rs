//! موتور دانلود: چند اتصال هم‌زمان، توقف و ادامه.
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

/// تکه‌ی `[start, end)` که `done` بایتش گرفته شده.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub start: u64,
    pub end: u64,
    pub done: u64,
}

/// چیزهایی که برای ادامه‌دادن لازم است.
#[derive(Clone, Default, Debug)]
pub struct Saved {
    pub total: u64,
    /// ETag یا تاریخ فایل؛ اگر فایل روی سرور عوض شود از اول می‌گیریم.
    pub tag: String,
    pub parts: Vec<Part>,
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
    pub state: Mutex<Saved>,
}

#[derive(Clone)]
pub struct Options {
    pub connections: usize,
    pub proxy: String,
    /// بایت بر ثانیه برای هر دانلود؛ صفر یعنی بدون محدودیت
    pub limit: u64,
}

pub fn split(total: u64, n: usize) -> Vec<Part> {
    let n = (n.max(1) as u64).min(total.div_ceil(512 * 1024)).max(1);
    let size = total / n;
    (0..n).map(|i| Part { start: i * size, end: if i == n - 1 { total } else { (i + 1) * size }, done: 0 }).collect()
}

/// نامی که سرور پیشنهاد می‌دهد نباید بتواند از پوشه‌ی دانلود بیرون برود.
pub fn safe_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches([' ', '.']);
    let stem = clean.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
    if clean.is_empty() {
        "download".into()
    } else if reserved {
        format!("_{clean}")
    } else {
        clean.chars().take(180).collect()
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn name_from(url: &str, disposition: Option<&str>) -> String {
    let mut plain = None;
    for item in disposition.unwrap_or("").split(';').map(str::trim) {
        if let Some(v) = item.strip_prefix("filename*=") {
            return safe_name(&percent_decode(v.rsplit("''").next().unwrap_or(v)));
        }
        if let Some(v) = item.strip_prefix("filename=") {
            plain = Some(v.trim_matches('"').to_owned());
        }
    }
    let from_url = || {
        let path = url.split(['?', '#']).next().unwrap_or(url);
        let path = path.split_once("://").map_or(path, |p| p.1);
        path.split_once('/').map_or(String::new(), |p| percent_decode(p.1.trim_end_matches('/').rsplit('/').next().unwrap_or("")))
    };
    safe_name(&plain.unwrap_or_else(from_url))
}

fn agent(o: &Options) -> Result<ureq::Agent, String> {
    let mut config = ureq::Agent::config_builder()
        .user_agent("Mozilla/5.0 FM-Downloader")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)));
    if !o.proxy.trim().is_empty() {
        config = config.proxy(Some(ureq::Proxy::new(o.proxy.trim()).map_err(|e| format!("proxy: {e}"))?));
    }
    Ok(config.build().into())
}

struct Info {
    total: u64,
    ranges: bool,
    name: String,
    tag: String,
}

fn probe(agent: &ureq::Agent, url: &str) -> Result<Info, String> {
    // بعضی سرورها HEAD را قبول نمی‌کنند؛ یک بایت می‌خواهیم
    let response = match agent.get(url).header("Range", "bytes=0-0").call() {
        Err(ureq::Error::StatusCode(416)) => agent.get(url).call(),
        other => other,
    }
    .map_err(|e| e.to_string())?;
    let header = |n: &str| response.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let ranges = response.status().as_u16() == 206;
    let total = if ranges {
        header("content-range").and_then(|v| v.rsplit('/').next()?.parse().ok()).unwrap_or(0)
    } else {
        header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0)
    };
    let tag = header("etag").filter(|t| !t.starts_with("W/")).or_else(|| header("last-modified")).unwrap_or_default();
    Ok(Info { total, ranges: ranges && total > 0, name: name_from(url, header("content-disposition").as_deref()), tag })
}

fn copy_body(mut from: impl Read, file: &mut fs::File, progress: &Progress, part: Option<usize>, limit: u64) -> Result<u64, String> {
    let mut buffer = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    let started = Instant::now();
    loop {
        if progress.stop.load(Relaxed) {
            return Ok(got);
        }
        let n = from.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(got);
        }
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        got += n as u64;
        progress.done.fetch_add(n as u64, Relaxed);
        if let Some(i) = part {
            progress.state.lock().unwrap().parts[i].done += n as u64;
        }
        if limit > 0 {
            let due = Duration::from_secs_f64(got as f64 / limit as f64);
            thread::sleep(due.saturating_sub(started.elapsed()).min(Duration::from_secs(1)));
        }
    }
}

fn fetch_part(agent: &ureq::Agent, url: &str, file: &Path, progress: &Progress, i: usize, tag: &str, limit: u64) -> Result<(), String> {
    let mut failures = 0;
    loop {
        let p = progress.state.lock().unwrap().parts[i].clone();
        if p.start + p.done >= p.end || progress.stop.load(Relaxed) {
            return Ok(());
        }
        let attempt = || -> Result<u64, String> {
            let mut request = agent.get(url).header("Range", format!("bytes={}-{}", p.start + p.done, p.end - 1));
            if !tag.is_empty() {
                request = request.header("If-Range", tag);
            }
            let response = request.call().map_err(|e| e.to_string())?;
            if response.status().as_u16() != 206 {
                return Err("the file changed on the server; remove it and download again".into());
            }
            let mut out = OpenOptions::new().write(true).open(file).map_err(|e| e.to_string())?;
            out.seek(SeekFrom::Start(p.start + p.done)).map_err(|e| e.to_string())?;
            let body = response.into_body().into_reader().take(p.end - p.start - p.done);
            copy_body(body, &mut out, progress, Some(i), limit)
        };
        match attempt() {
            Ok(n) if n > 0 => failures = 0,
            result => {
                failures += 1;
                if failures >= 5 {
                    return Err(result.err().unwrap_or_else(|| "the server stopped sending data".into()));
                }
                thread::sleep(Duration::from_secs(failures));
            }
        }
    }
}

/// نام آزاد: اگر فایلی هست، «name (2).ext»
fn free(dir: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut out = dir.join(name);
    let mut n = 2;
    while out.exists() || part_file(&out).exists() {
        out = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    out
}

pub fn part_file(target: &Path) -> PathBuf {
    let mut s = target.as_os_str().to_owned();
    s.push(".fmpart");
    s.into()
}

/// `Ok(true)` یعنی تمام شد، `Ok(false)` یعنی متوقف شد.
/// `target` خالی است تا وقتی نام فایل از سرور معلوم شود.
pub fn download(url: &str, dir: &Path, target: &Mutex<Option<PathBuf>>, progress: &Arc<Progress>, o: &Options) -> Result<bool, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("only http and https links".into());
    }
    let agent = agent(o)?;
    let info = probe(&agent, url)?;
    progress.total.store(info.total, Relaxed);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;

    let previous = target.lock().unwrap().clone();
    let saved = progress.state.lock().unwrap().clone();
    let resume = previous.as_ref().is_some_and(|t| part_file(t).exists())
        && info.ranges && saved.total == info.total && saved.tag == info.tag && !saved.parts.is_empty();
    let out = match previous {
        Some(t) if !t.exists() => t,
        _ => free(dir, &info.name),
    };
    *target.lock().unwrap() = Some(out.clone());
    let part = part_file(&out);

    if !resume {
        let file = fs::File::create(&part).map_err(|e| e.to_string())?;
        if info.ranges {
            file.set_len(info.total).map_err(|e| e.to_string())?;
        }
        *progress.state.lock().unwrap() = Saved { total: info.total, tag: info.tag.clone(), parts: if info.ranges { split(info.total, o.connections) } else { vec![] } };
    }
    let parts = progress.state.lock().unwrap().parts.clone();
    progress.done.store(parts.iter().map(|p| p.done).sum(), Relaxed);

    if info.ranges {
        let each = if o.limit == 0 { 0 } else { (o.limit / parts.len() as u64).max(1) };
        let errors: Vec<String> = thread::scope(|s| {
            let handles: Vec<_> = (0..parts.len()).map(|i| {
                let (agent, part, tag) = (&agent, &part, &info.tag);
                s.spawn(move || fetch_part(agent, url, part, progress, i, tag, each))
            }).collect();
            handles.into_iter().filter_map(|h| h.join().unwrap_or_else(|_| Err("internal error".into())).err()).collect()
        });
        if let Some(e) = errors.into_iter().next() {
            return Err(e);
        }
    } else {
        // سرور ادامه‌دادن بلد نیست: یک اتصال از اول
        let response = agent.get(url).call().map_err(|e| e.to_string())?;
        let mut file = fs::File::create(&part).map_err(|e| e.to_string())?;
        let got = copy_body(response.into_body().into_reader(), &mut file, progress, None, o.limit)?;
        if !progress.stop.load(Relaxed) && info.total > 0 && got != info.total {
            return Err("the connection closed early".into());
        }
    }
    if progress.stop.load(Relaxed) {
        return Ok(false);
    }
    if info.ranges && progress.done.load(Relaxed) != info.total {
        return Err("incomplete download".into());
    }
    let out = if out.exists() { free(dir, &info.name) } else { out };
    fs::rename(&part, &out).map_err(|e| e.to_string())?;
    // مثل مرورگرها: ویندوز بداند فایل از اینترنت آمده تا SmartScreen کار کند
    if cfg!(windows) {
        let mut mark = out.clone().into_os_string();
        mark.push(":Zone.Identifier");
        let _ = fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    *target.lock().unwrap() = Some(out);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufRead, net::TcpListener};

    /// سرور کوچک محلی با پشتیبانی Range
    fn serve(data: Arc<Vec<u8>>, ranges: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/files/test%20data.bin", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let data = data.clone();
                thread::spawn(move || {
                    let mut reader = std::io::BufReader::new(stream);
                    let mut range = None;
                    let mut line = String::new();
                    while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                        if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            let (a, b) = v.trim().split_once('-').unwrap();
                            range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap() + 1));
                        }
                        line.clear();
                    }
                    let mut s = reader.into_inner();
                    let (head, body) = match range.filter(|_| ranges) {
                        Some((a, b)) => (format!("206 Partial Content\r\nContent-Range: bytes {a}-{}/{}", b - 1, data.len()), &data[a..b]),
                        None => ("200 OK".to_owned(), &data[..]),
                    };
                    let _ = write!(s, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(body);
                });
            }
        });
        url
    }

    fn data() -> Arc<Vec<u8>> {
        Arc::new((0..3_000_000u32).map(|i| (i % 251) as u8).collect())
    }

    #[test]
    fn segmented_pause_resume_and_plain() {
        let dir = std::env::temp_dir().join(format!("fm-dl-{}", std::process::id()));
        let o = Options { connections: 4, proxy: String::new(), limit: 1_000_000 };
        for ranges in [true, false] {
            let url = serve(data(), ranges);
            let target = Mutex::new(None);
            let progress = Arc::new(Progress::default());
            let stopper = progress.clone();
            thread::spawn(move || {
                while stopper.done.load(Relaxed) == 0 {
                    thread::sleep(Duration::from_millis(5));
                }
                stopper.stop.store(true, Relaxed);
            });
            assert_eq!(download(&url, &dir, &target, &progress, &o), Ok(false));
            assert!(!target.lock().unwrap().clone().unwrap().exists());
            progress.stop.store(false, Relaxed);
            let fast = Options { limit: 0, ..o.clone() };
            assert_eq!(download(&url, &dir, &target, &progress, &fast), Ok(true));
            let out = target.lock().unwrap().clone().unwrap();
            assert_eq!(fs::read(&out).unwrap(), *data());
            assert!(out.file_name().unwrap().to_string_lossy().starts_with("test data"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_stay_inside_the_folder() {
        assert_eq!(name_from("http://a/b", Some("attachment; filename=\"..\\..\\evil.exe\"")), "evil.exe");
        assert_eq!(name_from("http://a.com/x/%D8%A7.zip?y=1", None), "ا.zip");
        assert_eq!(name_from("http://a.com/", None), "download");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(split(10_000_000, 4).iter().map(|p| p.end - p.start).sum::<u64>(), 10_000_000);
        assert_eq!(split(100, 8).len(), 1);
    }
}
