//! داده‌های Task Manager: پردازش‌ها، GPU و دیسک، سرویس‌ها، اتصال‌های شبکه و برنامه‌های شروع خودکار.
//! همه با دسترسی معمولی کار می‌کنند؛ کارهایی که دسترسی مدیر می‌خواهند خطایشان را برمی‌گردانند.
use std::{net::IpAddr, path::PathBuf};

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    /// درصد از کل پردازنده
    pub cpu: f32,
    /// حافظه‌ی اختصاصی (مثل خود Task Manager)
    pub mem: u64,
    /// بایت بر ثانیه
    pub read: u64,
    pub write: u64,
    /// درصد
    pub gpu: f32,
    pub threads: u32,
    pub handles: u32,
    /// زمان شروع، FILETIME
    pub started: u64,
    pub suspended: bool,
    pub exe: Option<PathBuf>,
}

/// یک ردیف خام از `NtQuerySystemInformation(SystemProcessInformation)`.
#[derive(Debug, PartialEq)]
pub struct Raw {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    pub cpu_time: u64,
    pub mem: u64,
    pub read: u64,
    pub write: u64,
    pub threads: u32,
    pub handles: u32,
    pub started: u64,
    pub suspended: bool,
}

const HEADER: usize = 256;
const THREAD: usize = 80;

/// بافر ویندوز ۶۴ بیتی را می‌خواند. `base` نشانی بافر در حافظه است (برای اشاره‌گر نام).
pub fn parse_processes(buffer: &[u8], base: usize) -> Vec<Raw> {
    let u16_at = |at: usize| buffer.get(at..at + 2).map_or(0, |b| u16::from_le_bytes(b.try_into().unwrap()));
    let u32_at = |at: usize| buffer.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    let u64_at = |at: usize| buffer.get(at..at + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
    let mut out = vec![];
    let mut at = 0usize;
    while at + HEADER <= buffer.len() {
        let pid = u64_at(at + 80) as u32;
        let length = u16_at(at + 56) as usize / 2;
        let text = (u64_at(at + 64) as usize).checked_sub(base);
        let name = match text {
            Some(start) if length > 0 && start + length * 2 <= buffer.len() => String::from_utf16_lossy(&(0..length).map(|i| u16_at(start + i * 2)).collect::<Vec<_>>()),
            _ if pid == 0 => "System Idle Process".into(),
            _ => "System".into(),
        };
        let threads = u32_at(at + 4);
        // وقتی همه‌ی رشته‌ها «معلق» باشند، پردازش متوقف است
        let suspended = pid != 0
            && threads > 0
            && (0..threads as usize).all(|i| {
                let t = at + HEADER + i * THREAD;
                t + THREAD <= buffer.len() && u32_at(t + 68) == 5 && u32_at(t + 72) == 5
            });
        out.push(Raw {
            pid,
            parent: u64_at(at + 88) as u32,
            name,
            cpu_time: u64_at(at + 40).saturating_add(u64_at(at + 48)),
            // اگر بخش اختصاصی گزارش نشد، کل حافظه‌ی در دسترس پردازش
            mem: match u64_at(at + 8) {
                0 => u64_at(at + 144),
                private => private,
            },
            read: u64_at(at + 232),
            write: u64_at(at + 240),
            threads,
            handles: u32_at(at + 96),
            started: u64_at(at + 32),
            suspended,
        });
        let next = u32_at(at) as usize;
        if next == 0 {
            break;
        }
        at += next;
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub udp: bool,
    pub local: IpAddr,
    pub local_port: u16,
    pub remote: Option<(IpAddr, u16)>,
    pub state: &'static str,
    pub pid: u32,
}

fn tcp_state(n: u32) -> &'static str {
    ["", "Closed", "Listening", "SYN sent", "SYN received", "Established", "FIN wait 1", "FIN wait 2", "Close wait", "Closing", "Last ACK", "Time wait", "Delete TCB"].get(n as usize).copied().unwrap_or("")
}

/// جدول‌های `GetExtendedTcpTable` و `GetExtendedUdpTable`: یک عدد تعداد و بعد ردیف‌ها.
pub fn parse_table(buffer: &[u8], udp: bool, v6: bool) -> Vec<Connection> {
    let size = match (udp, v6) {
        (false, false) => 24,
        (false, true) => 56,
        (true, false) => 12,
        (true, true) => 28,
    };
    let Some(count) = buffer.get(..4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize) else { return vec![] };
    buffer[4..]
        .chunks_exact(size)
        .take(count)
        .map(|row| {
            let word = |at: usize| u32::from_le_bytes(row[at..at + 4].try_into().unwrap());
            // درگاه به ترتیب شبکه ذخیره شده
            let port = |at: usize| u16::from_be_bytes([row[at], row[at + 1]]);
            let v4 = |at: usize| IpAddr::from(<[u8; 4]>::try_from(&row[at..at + 4]).unwrap());
            let long = |at: usize| IpAddr::from(<[u8; 16]>::try_from(&row[at..at + 16]).unwrap());
            match (udp, v6) {
                (false, false) => {
                    let state = tcp_state(word(0));
                    Connection { udp, local: v4(4), local_port: port(8), remote: (state != "Listening").then(|| (v4(12), port(16))), state, pid: word(20) }
                }
                (false, true) => {
                    let state = tcp_state(word(48));
                    Connection { udp, local: long(0), local_port: port(20), remote: (state != "Listening").then(|| (long(24), port(44))), state, pid: word(52) }
                }
                (true, false) => Connection { udp, local: v4(0), local_port: port(4), remote: None, state: "", pid: word(8) },
                (true, true) => Connection { udp, local: long(0), local_port: port(20), remote: None, state: "", pid: word(24) },
            }
        })
        .collect()
}

/// `pid_1234_luid_0x0_0x1_phys_0_eng_0_engtype_3D` → (1234, بقیه‌ی نام = یک موتور GPU)
pub fn gpu_engine(instance: &str) -> Option<(u32, &str)> {
    let (pid, engine) = instance.strip_prefix("pid_")?.split_once('_')?;
    Some((pid.parse().ok()?, engine))
}

#[derive(Clone, Default, Debug)]
pub struct Info {
    pub description: String,
    pub company: String,
    pub version: String,
}

#[derive(Clone, Default)]
pub struct Counters {
    /// None یعنی این دستگاه چنین شمارنده‌ای ندارد
    pub gpu: Option<f32>,
    pub gpu_memory: Option<u64>,
    pub disk_active: Option<f32>,
    /// سرعت فعلی نسبت به سرعت پایه‌ی پردازنده، درصد
    pub performance: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Service {
    pub name: String,
    pub title: String,
    pub pid: u32,
    pub running: bool,
    /// Automatic / Manual / Disabled
    pub start: &'static str,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    UserRun,
    MachineRun,
    MachineRun32,
    UserFolder,
    CommonFolder,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::UserRun => "Registry (user)",
            Source::MachineRun => "Registry (all users)",
            Source::MachineRun32 => "Registry (all users, 32-bit)",
            Source::UserFolder => "Startup folder",
            Source::CommonFolder => "Startup folder (all users)",
        }
    }
    /// فقط موارد خود کاربر بدون دسترسی مدیر عوض می‌شوند
    pub fn editable(self) -> bool {
        matches!(self, Source::UserRun | Source::UserFolder)
    }
}

#[derive(Clone, Debug)]
pub struct Startup {
    pub name: String,
    pub command: String,
    pub source: Source,
    pub enabled: bool,
}

/// مسیر برنامه از دل یک خط فرمان
pub fn command_exe(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split_once('"').map(|(exe, _)| exe.into());
    }
    let lower = command.to_ascii_lowercase();
    match lower.find(".exe") {
        Some(end) => Some(command[..end + 4].into()),
        None => command.split_whitespace().next().map(PathBuf::from),
    }
}

/// مقدار StartupApproved: بایت اول زوج یعنی روشن (همان قرارداد خود ویندوز)
pub fn approved(value: Option<&[u8]>) -> bool {
    value.and_then(|v| v.first()).is_none_or(|b| b % 2 == 0)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Priority {
    Idle,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
}

/// بستن این‌ها ویندوز را از کار می‌اندازد
pub fn is_critical(name: &str) -> bool {
    ["system", "secure system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "services.exe", "lsass.exe", "winlogon.exe", "memory compression"].iter().any(|c| name.eq_ignore_ascii_case(c))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::{collections::HashMap, ffi::c_void, os::windows::ffi::OsStrExt, path::Path, time::Instant};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        NetworkManagement::IpHelper::{GetExtendedTcpTable, GetExtendedUdpTable},
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{Performance::*, Services::*, Threading::*},
        UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsHungAppWindow},
    };

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(class: i32, buffer: *mut c_void, length: u32, needed: *mut u32) -> i32;
        fn NtSuspendProcess(process: HANDLE) -> i32;
        fn NtResumeProcess(process: HANDLE) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    unsafe fn text(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        unsafe {
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        }
    }

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn open(pid: u32, access: u32) -> Option<Handle> {
        let h = unsafe { OpenProcess(access, 0, pid) };
        (!h.is_null()).then_some(Handle(h))
    }

    fn path_of(pid: u32) -> Option<PathBuf> {
        let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        (unsafe { QueryFullProcessImageNameW(process.0, 0, path.as_mut_ptr(), &mut length) } != 0).then(|| String::from_utf16_lossy(&path[..length as usize]).into())
    }

    pub struct Sampler {
        /// (cpu, read, write) برای هر (pid, زمان شروع)
        last: HashMap<(u32, u64), (u64, u64, u64)>,
        paths: HashMap<(u32, u64), Option<PathBuf>>,
        when: Instant,
        buffer: Vec<u64>,
        cores: f32,
    }

    impl Sampler {
        pub fn new() -> Self {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
            Sampler { last: HashMap::new(), paths: HashMap::new(), when: Instant::now(), buffer: vec![0; 1 << 17], cores }
        }

        pub fn sample(&mut self) -> Vec<Proc> {
            let mut raw = vec![];
            for _ in 0..4 {
                let mut needed = 0;
                let bytes = self.buffer.len() * 8;
                let status = unsafe { NtQuerySystemInformation(5, self.buffer.as_mut_ptr().cast(), bytes as u32, &mut needed) };
                if status >= 0 {
                    let view = unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), bytes) };
                    raw = parse_processes(view, self.buffer.as_ptr() as usize);
                    break;
                }
                self.buffer.resize((needed as usize).max(bytes * 2) / 8 + 4096, 0);
            }
            let seconds = self.when.elapsed().as_secs_f64().max(0.1);
            self.when = Instant::now();
            let mut seen = HashMap::with_capacity(raw.len());
            let mut out = Vec::with_capacity(raw.len());
            for r in raw {
                // پردازش «بیکاری» مصرف واقعی نیست
                if r.pid == 0 {
                    continue;
                }
                let key = (r.pid, r.started);
                let before = self.last.get(&key).copied();
                seen.insert(key, (r.cpu_time, r.read, r.write));
                let (cpu, read, write) = before.map_or((0.0, 0, 0), |(c, rd, wr)| {
                    let rate = |now: u64, then: u64| (now.saturating_sub(then) as f64 / seconds) as u64;
                    ((r.cpu_time.saturating_sub(c) as f64 / 1e7 / seconds * 100.0) as f32 / self.cores, rate(r.read, rd), rate(r.write, wr))
                });
                let exe = self.paths.entry(key).or_insert_with(|| path_of(r.pid)).clone();
                out.push(Proc { pid: r.pid, parent: r.parent, name: r.name, cpu: cpu.clamp(0.0, 100.0), mem: r.mem, read, write, gpu: 0.0, threads: r.threads, handles: r.handles, started: r.started, suspended: r.suspended, exe });
            }
            self.paths.retain(|k, _| seen.contains_key(k));
            self.last = seen;
            out
        }
    }

    /// شمارنده‌های کارایی خود ویندوز (PDH)
    pub struct Pdh {
        query: PDH_HQUERY,
        engines: PDH_HCOUNTER,
        memory: PDH_HCOUNTER,
        idle: PDH_HCOUNTER,
        performance: PDH_HCOUNTER,
    }

    impl Pdh {
        pub fn new() -> Self {
            let mut query = std::ptr::null_mut();
            let opened = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } == 0;
            let add = |path: &str| {
                let mut counter = std::ptr::null_mut();
                if opened && unsafe { PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut counter) } != 0 {
                    return std::ptr::null_mut();
                }
                counter
            };
            let p = Pdh {
                engines: add(r"\GPU Engine(*)\Utilization Percentage"),
                memory: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                idle: add(r"\PhysicalDisk(_Total)\% Idle Time"),
                performance: add(r"\Processor Information(_Total)\% Processor Performance"),
                query,
            };
            if opened {
                unsafe { PdhCollectQueryData(query) };
            }
            p
        }

        fn one(counter: PDH_HCOUNTER) -> Option<f64> {
            if counter.is_null() {
                return None;
            }
            let mut value: PDH_FMT_COUNTERVALUE = unsafe { std::mem::zeroed() };
            let code = unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut value) };
            (code == 0 && value.CStatus <= 1).then(|| unsafe { value.Anonymous.doubleValue })
        }

        fn many(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
            if counter.is_null() {
                return None;
            }
            let (mut bytes, mut count) = (0u32, 0u32);
            let code = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, std::ptr::null_mut()) };
            if code != PDH_MORE_DATA || bytes == 0 {
                return (code == 0).then(Vec::new);
            }
            // u64 تا ترازبندی ساختار درست باشد
            let mut buffer = vec![0u64; bytes as usize / 8 + 1];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items) } != 0 {
                return None;
            }
            Some((0..count as usize).map(|i| unsafe { (text((*items.add(i)).szName), (*items.add(i)).FmtValue.Anonymous.doubleValue) }).collect())
        }

        /// شمارنده‌ها و درصد GPU هر پردازش
        pub fn sample(&mut self) -> (Counters, HashMap<u32, f32>) {
            let mut counters = Counters::default();
            let mut per_process: HashMap<u32, f32> = HashMap::new();
            if self.query.is_null() || unsafe { PdhCollectQueryData(self.query) } != 0 {
                return (counters, per_process);
            }
            if let Some(items) = Self::many(self.engines) {
                let mut engines: HashMap<String, f32> = HashMap::new();
                let mut each: HashMap<(u32, String), f32> = HashMap::new();
                for (name, value) in &items {
                    let Some((pid, engine)) = gpu_engine(name) else { continue };
                    *engines.entry(engine.to_owned()).or_default() += *value as f32;
                    let kind = engine.rsplit("engtype_").next().unwrap_or("").to_owned();
                    *each.entry((pid, kind)).or_default() += *value as f32;
                }
                // مثل Task Manager: شلوغ‌ترین موتور
                for ((pid, _), v) in each {
                    let top = per_process.entry(pid).or_default();
                    *top = top.max(v).min(100.0);
                }
                counters.gpu = (!items.is_empty()).then(|| engines.values().copied().fold(0.0, f32::max).min(100.0));
            }
            counters.gpu_memory = Self::many(self.memory).filter(|m| !m.is_empty()).map(|m| m.iter().map(|(_, v)| *v).sum::<f64>() as u64);
            counters.disk_active = Self::one(self.idle).map(|idle| (100.0 - idle).clamp(0.0, 100.0) as f32);
            counters.performance = Self::one(self.performance).map(|v| v as f32);
            (counters, per_process)
        }
    }

    /// (عنوان اولین پنجره، آیا پنجره‌ای پاسخ نمی‌دهد) برای هر پردازشی که پنجره دارد
    pub fn app_windows() -> HashMap<u32, (String, bool)> {
        let mut out: HashMap<u32, (String, bool)> = HashMap::new();
        for w in crate::win::windows() {
            let window = w.hwnd as *mut c_void;
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(window, &mut pid) };
            let hung = unsafe { IsHungAppWindow(window) } != 0;
            out.entry(pid).and_modify(|e| e.1 |= hung).or_insert((w.title, hung));
        }
        out
    }

    /// توضیح، سازنده و نسخه از منابع خود فایل
    pub fn file_info(path: &Path) -> Info {
        let mut info = Info::default();
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let size = GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut());
            if size == 0 {
                return info;
            }
            let mut data = vec![0u8; size as usize];
            if GetFileVersionInfoW(name.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
                return info;
            }
            let query = |key: &str| {
                let (mut value, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
                (VerQueryValueW(data.as_ptr().cast(), wide(key).as_ptr(), &mut value, &mut length) != 0 && length > 0).then_some((value, length))
            };
            let mut languages = vec![];
            if let Some((value, length)) = query(r"\VarFileInfo\Translation") {
                let pairs = std::slice::from_raw_parts(value.cast::<u16>(), length as usize / 2);
                languages.extend(pairs.chunks_exact(2).map(|p| format!("{:04x}{:04x}", p[0], p[1])));
            }
            languages.extend(["040904b0".to_owned(), "040904e4".to_owned()]);
            let field = |key: &str| {
                languages
                    .iter()
                    .find_map(|l| {
                        let (value, _) = query(&format!(r"\StringFileInfo\{l}\{key}"))?;
                        let t = text(value.cast()).trim().to_owned();
                        (!t.is_empty()).then_some(t)
                    })
                    .unwrap_or_default()
            };
            info.description = field("FileDescription");
            info.company = field("CompanyName");
            info.version = field("ProductVersion");
        }
        info
    }

    fn fail() -> String {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(5) { "Access denied (needs administrator)".into() } else { e.to_string() }
    }

    fn act(pid: u32, access: u32, f: impl FnOnce(HANDLE) -> bool) -> Result<(), String> {
        let process = open(pid, access).ok_or_else(fail)?;
        if f(process.0) { Ok(()) } else { Err(fail()) }
    }

    pub fn terminate(pid: u32) -> Result<(), String> {
        act(pid, PROCESS_TERMINATE, |h| unsafe { TerminateProcess(h, 1) } != 0)
    }

    pub fn suspend(pid: u32, on: bool) -> Result<(), String> {
        act(pid, PROCESS_SUSPEND_RESUME, |h| unsafe { if on { NtSuspendProcess(h) } else { NtResumeProcess(h) } } >= 0)
    }

    pub fn set_priority(pid: u32, priority: Priority) -> Result<(), String> {
        let class = match priority {
            Priority::Idle => IDLE_PRIORITY_CLASS,
            Priority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            Priority::Normal => NORMAL_PRIORITY_CLASS,
            Priority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            Priority::High => HIGH_PRIORITY_CLASS,
        };
        act(pid, PROCESS_SET_INFORMATION, |h| unsafe { SetPriorityClass(h, class) } != 0)
    }

    /// حالت کم‌مصرف ویندوز ۱۱ (EcoQoS) همراه اولویت پایین
    pub fn efficiency(pid: u32, on: bool) -> Result<(), String> {
        set_priority(pid, if on { Priority::Idle } else { Priority::Normal })?;
        act(pid, PROCESS_SET_INFORMATION, |h| {
            let mut state: PROCESS_POWER_THROTTLING_STATE = unsafe { std::mem::zeroed() };
            state.Version = 1;
            state.ControlMask = if on { 1 } else { 0 };
            state.StateMask = if on { 1 } else { 0 };
            unsafe { SetProcessInformation(h, ProcessPowerThrottling, (&raw const state).cast(), std::mem::size_of_val(&state) as u32) != 0 }
        })
    }

    pub fn properties(path: &Path) {
        use windows_sys::Win32::UI::Shell::{SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, ShellExecuteExW};
        let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let verb = wide("properties");
        unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_INVOKEIDLIST;
            info.lpVerb = verb.as_ptr();
            info.lpFile = file.as_ptr();
            info.nShow = 5;
            ShellExecuteExW(&mut info);
        }
    }

    pub fn connections() -> Vec<Connection> {
        let mut out = vec![];
        for (udp, v6) in [(false, false), (false, true), (true, false), (true, true)] {
            let family = if v6 { 23 } else { 2 };
            let mut size = 0u32;
            let mut buffer: Vec<u8> = vec![];
            for _ in 0..4 {
                let pointer = if buffer.is_empty() { std::ptr::null_mut() } else { buffer.as_mut_ptr().cast() };
                // 5 = TCP_TABLE_OWNER_PID_ALL ، 1 = UDP_TABLE_OWNER_PID
                let code = unsafe { if udp { GetExtendedUdpTable(pointer, &mut size, 0, family, 1, 0) } else { GetExtendedTcpTable(pointer, &mut size, 0, family, 5, 0) } };
                if code == 0 && !buffer.is_empty() {
                    out.extend(parse_table(&buffer, udp, v6));
                    break;
                }
                buffer = vec![0; size as usize + 1024];
                size = buffer.len() as u32;
            }
        }
        out
    }

    struct Scm(SC_HANDLE);
    impl Drop for Scm {
        fn drop(&mut self) {
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    fn manager(access: u32) -> Option<Scm> {
        let h = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), access) };
        (!h.is_null()).then(|| Scm(h))
    }

    fn start_type(manager: &Scm, name: *const u16) -> &'static str {
        let h = unsafe { OpenServiceW(manager.0, name, SERVICE_QUERY_CONFIG) };
        if h.is_null() {
            return "";
        }
        let service = Scm(h);
        let mut buffer = vec![0u64; 1024];
        let mut needed = 0;
        let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        if unsafe { QueryServiceConfigW(service.0, config, 8192, &mut needed) } == 0 {
            return "";
        }
        match unsafe { (*config).dwStartType } {
            2 => "Automatic",
            3 => "Manual",
            4 => "Disabled",
            _ => "System",
        }
    }

    pub fn services() -> Vec<Service> {
        let Some(scm) = manager(SC_MANAGER_ENUMERATE_SERVICE) else { return vec![] };
        let mut buffer = vec![0u64; 32 * 1024];
        let mut resume = 0u32;
        let mut out = vec![];
        for _ in 0..8 {
            let (mut needed, mut count) = (0, 0);
            let ok = unsafe { EnumServicesStatusExW(scm.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, buffer.as_mut_ptr().cast(), (buffer.len() * 8) as u32, &mut needed, &mut count, &mut resume, std::ptr::null()) };
            let items = buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>();
            for i in 0..count as usize {
                let s = unsafe { &*items.add(i) };
                let state = s.ServiceStatusProcess.dwCurrentState;
                out.push(Service {
                    name: unsafe { text(s.lpServiceName) },
                    title: unsafe { text(s.lpDisplayName) },
                    pid: s.ServiceStatusProcess.dwProcessId,
                    running: state == SERVICE_RUNNING,
                    start: start_type(&scm, s.lpServiceName),
                });
            }
            // ۲۳۴ = ERROR_MORE_DATA
            if ok != 0 || std::io::Error::last_os_error().raw_os_error() != Some(234) {
                break;
            }
        }
        out
    }

    pub fn control_service(name: &str, start: bool) -> Result<(), String> {
        let scm = manager(SC_MANAGER_CONNECT).ok_or_else(fail)?;
        let access = if start { SERVICE_START } else { SERVICE_STOP };
        let h = unsafe { OpenServiceW(scm.0, wide(name).as_ptr(), access) };
        if h.is_null() {
            return Err(fail());
        }
        let service = Scm(h);
        let ok = if start {
            unsafe { StartServiceW(service.0, 0, std::ptr::null()) }
        } else {
            let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
            unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) }
        };
        if ok != 0 { Ok(()) } else { Err(fail()) }
    }

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

    fn folder(source: Source) -> Option<PathBuf> {
        let base = match source {
            Source::UserFolder => std::env::var_os("APPDATA")?,
            _ => std::env::var_os("ProgramData")?,
        };
        Some(Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
    }

    fn approval(source: Source) -> (crate::sys::reg::Hive, String) {
        use crate::sys::reg::Hive;
        let (hive, kind) = match source {
            Source::UserRun => (Hive::User, "Run"),
            Source::MachineRun => (Hive::Machine, "Run"),
            Source::MachineRun32 => (Hive::Machine, "Run32"),
            Source::UserFolder => (Hive::User, "StartupFolder"),
            Source::CommonFolder => (Hive::Machine, "StartupFolder"),
        };
        (hive, format!(r"{APPROVED}\{kind}"))
    }

    pub fn startup() -> Vec<Startup> {
        use crate::sys::reg::{self, Hive};
        let mut out = vec![];
        for (source, hive, key) in [(Source::UserRun, Hive::User, RUN), (Source::MachineRun, Hive::Machine, RUN), (Source::MachineRun32, Hive::Machine, RUN32)] {
            for (name, command) in reg::values(hive, key) {
                out.push(Startup { name, command, source, enabled: true });
            }
        }
        for source in [Source::UserFolder, Source::CommonFolder] {
            let Some(dir) = folder(source) else { continue };
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.eq_ignore_ascii_case("desktop.ini") {
                    out.push(Startup { name, command: entry.path().display().to_string(), source, enabled: true });
                }
            }
        }
        for item in &mut out {
            let (hive, key) = approval(item.source);
            item.enabled = approved(reg::get_binary(hive, &key, &item.name).as_deref());
        }
        out
    }

    pub fn set_startup(item: &Startup, enabled: bool) -> Result<(), String> {
        if !item.source.editable() {
            return Err("Needs administrator".into());
        }
        let mut value = [0u8; 12];
        value[0] = if enabled { 2 } else { 3 };
        crate::sys::reg::set_binary(&approval(item.source).1, &item.name, &value)
    }
}

/// نمونه‌ی ساده برای ساخت و دیدن ظاهر روی لینوکس
#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::{collections::HashMap, path::Path};
    use sysinfo::{ProcessesToUpdate, System};

    pub struct Sampler {
        sys: System,
        when: std::time::Instant,
    }

    impl Sampler {
        pub fn new() -> Self {
            Sampler { sys: System::new().expect("system information"), when: std::time::Instant::now() }
        }
        pub fn sample(&mut self) -> Vec<Proc> {
            self.sys.refresh_processes(ProcessesToUpdate::All, true);
            let seconds = self.when.elapsed().as_secs_f64().max(0.1);
            self.when = std::time::Instant::now();
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
            self.sys
                .processes()
                .values()
                .filter(|p| p.thread_kind().is_none())
                .map(|p| {
                    let d = p.disk_usage();
                    Proc {
                        pid: p.pid().as_u32(),
                        parent: p.parent().map_or(0, |p| p.as_u32()),
                        name: p.name().to_string_lossy().into_owned(),
                        cpu: p.cpu_usage() / cores,
                        mem: p.memory(),
                        read: (d.read_bytes as f64 / seconds) as u64,
                        write: (d.written_bytes as f64 / seconds) as u64,
                        threads: p.tasks().map_or(1, |t| t.len() as u32),
                        exe: p.exe().map(PathBuf::from),
                        ..Default::default()
                    }
                })
                .collect()
        }
    }

    pub struct Pdh;
    impl Pdh {
        pub fn new() -> Self {
            Pdh
        }
        pub fn sample(&mut self) -> (Counters, HashMap<u32, f32>) {
            Default::default()
        }
    }

    const DENIED: &str = "Only available on Windows";

    pub fn app_windows() -> HashMap<u32, (String, bool)> {
        HashMap::new()
    }
    pub fn file_info(_: &Path) -> Info {
        Info::default()
    }
    pub fn terminate(pid: u32) -> Result<(), String> {
        match std::process::Command::new("kill").arg(pid.to_string()).status() {
            Ok(s) if s.success() => Ok(()),
            _ => Err(DENIED.into()),
        }
    }
    pub fn suspend(_: u32, _: bool) -> Result<(), String> {
        Err(DENIED.into())
    }
    pub fn set_priority(_: u32, _: Priority) -> Result<(), String> {
        Err(DENIED.into())
    }
    pub fn efficiency(_: u32, _: bool) -> Result<(), String> {
        Err(DENIED.into())
    }
    pub fn properties(_: &Path) {}
    pub fn connections() -> Vec<Connection> {
        vec![]
    }
    pub fn services() -> Vec<Service> {
        vec![]
    }
    pub fn control_service(_: &str, _: bool) -> Result<(), String> {
        Err(DENIED.into())
    }
    pub fn startup() -> Vec<Startup> {
        vec![]
    }
    pub fn set_startup(_: &Startup, _: bool) -> Result<(), String> {
        Err(DENIED.into())
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_buffer() {
        let base = 0x1000;
        let mut b = vec![0u8; (HEADER + THREAD) * 2 + 16];
        let put = |b: &mut Vec<u8>, at: usize, v: u64, n: usize| b[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
        let second = HEADER + THREAD;
        let name_at = second * 2;
        for (at, pid) in [(0, 10u64), (second, 20)] {
            put(&mut b, at, if at == 0 { second as u64 } else { 0 }, 4);
            put(&mut b, at + 4, 1, 4);
            put(&mut b, at + 8, 4096, 8);
            put(&mut b, at + 40, 5, 8);
            put(&mut b, at + 48, 7, 8);
            put(&mut b, at + 56, 4, 2);
            put(&mut b, at + 64, (base + name_at) as u64, 8);
            put(&mut b, at + 80, pid, 8);
        }
        // رشته‌ی پردازش دوم معلق است
        put(&mut b, second + HEADER + 68, 5, 4);
        put(&mut b, second + HEADER + 72, 5, 4);
        b[name_at..name_at + 4].copy_from_slice(&[b'a', 0, b'b', 0]);
        let found = parse_processes(&b, base);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].pid, found[0].name.as_str(), found[0].mem, found[0].cpu_time, found[0].suspended), (10, "ab", 4096, 12, false));
        assert_eq!((found[1].pid, found[1].suspended), (20, true));
        // بافر بریده یا اشاره‌گر خراب نباید از کار بیندازد
        assert!(parse_processes(&b[..100], base).is_empty());
        assert_eq!(parse_processes(&b, 0)[0].name, "System");
    }

    #[test]
    fn network_tables() {
        let mut b = 1u32.to_le_bytes().to_vec();
        for v in [2u32.to_le_bytes(), [127, 0, 0, 1], [0x1F, 0x90, 0, 0], [0; 4], [0; 4], 42u32.to_le_bytes()] {
            b.extend(v);
        }
        let c = &parse_table(&b, false, false)[0];
        assert_eq!((c.local.to_string().as_str(), c.local_port, c.state, c.pid, c.remote), ("127.0.0.1", 8080, "Listening", 42, None));
        assert!(parse_table(&[1, 0, 0, 0, 9], false, false).is_empty());
    }

    #[test]
    fn small_parsers() {
        assert_eq!(gpu_engine("pid_12_luid_0x1_phys_0_eng_3_engtype_3D"), Some((12, "luid_0x1_phys_0_eng_3_engtype_3D")));
        assert_eq!(command_exe(r#""C:\a b\x.exe" -silent"#), Some(r"C:\a b\x.exe".into()));
        assert_eq!(command_exe(r"C:\a b\x.EXE /min"), Some(r"C:\a b\x.EXE".into()));
        assert!(approved(None) && approved(Some(&[2, 0])) && approved(Some(&[6])) && !approved(Some(&[3])));
        assert!(is_critical("CSRSS.EXE") && !is_critical("chrome.exe"));
    }
}
