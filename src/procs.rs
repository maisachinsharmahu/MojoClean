//! Running programs: who is using memory and CPU, and what must not be
//! cleaned because it is open.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct Proc {
    pub pid: i32,
    pub path: PathBuf,
}

pub fn list() -> Vec<Proc> {
    let mut pids = vec![0i32; 8192];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
    pids.truncate(n.max(0) as usize);
    let mut buf = vec![0u8; 4096];
    pids.into_iter()
        .filter(|&p| p > 0)
        .filter_map(|pid| {
            let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
            let path = std::str::from_utf8(buf.get(..usize::try_from(n).ok()?)?).ok()?;
            (!path.is_empty()).then(|| Proc {
                pid,
                path: path.into(),
            })
        })
        .collect()
}

pub fn working_folder(pid: i32) -> Option<PathBuf> {
    let mut info: libc::proc_vnodepathinfo = unsafe { zeroed() };
    let size = size_of::<libc::proc_vnodepathinfo>() as i32;
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if n < size {
        return None;
    }
    let path = unsafe { std::ffi::CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast()) };
    let path = PathBuf::from(path.to_string_lossy().into_owned());
    (path.components().count() > 1).then_some(path)
}

/// The outermost .app a program belongs to, or the program itself.
pub fn owner(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        out.push(c);
        if out.extension().is_some_and(|e| e == "app") {
            break;
        }
    }
    out
}

pub struct Running {
    paths: Vec<PathBuf>,
    /// The folder each program works in, for example a dev server's project.
    folders: Vec<PathBuf>,
    /// Lower-case app names and bundle ids.
    names: Vec<String>,
}

pub fn running() -> Running {
    let all = list();
    let folders = all.iter().filter_map(|p| working_folder(p.pid)).collect();
    let paths: Vec<PathBuf> = all.into_iter().map(|p| p.path).collect();
    let mut names = crate::mac::running_ids();
    for p in &paths {
        let o = owner(p);
        if o.extension().is_some() {
            names.push(
                o.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            );
        }
    }
    names.sort();
    names.dedup();
    Running {
        paths,
        folders,
        names,
    }
}

impl Running {
    /// Errs towards "yes": "BraveSoftware" matches the running "Brave Browser",
    /// and "com.app.helper" matches the running "com.app".
    pub fn has(&self, id: &str) -> bool {
        let id = id.to_lowercase();
        self.names.iter().any(|n| {
            n == &id
                || (n.contains('.') && id.starts_with(&format!("{n}.")))
                || (id.contains('.') && n.starts_with(&format!("{id}.")))
                || (!id.contains('.')
                    && id.len() > 3
                    && n.split([' ', '.'])
                        .any(|w| w.len() > 3 && (id.contains(w) || w.contains(&id))))
        })
    }
    pub fn uses(&self, folder: &Path) -> bool {
        self.paths.iter().any(|p| p.starts_with(folder))
    }
    /// Is a program running from this folder, or working in it?
    pub fn inside(&self, folder: &Path) -> bool {
        self.uses(folder) || self.folders.iter().any(|f| f.starts_with(folder))
    }
    /// Must this item be left alone because something is using it?
    pub fn blocks(&self, item: &crate::junk::Item) -> bool {
        let project = crate::guard::is_build_folder(&item.path)
            .then(|| item.path.parent())
            .flatten();
        self.uses(&item.path)
            || (!item.app.is_empty() && self.has(&item.app))
            || project.is_some_and(|p| self.folders.iter().any(|f| f.starts_with(p)))
    }
}

#[derive(Clone, Copy, Default)]
struct Use {
    memory: u64,
    cpu_ns: u64,
}

fn usage(pid: i32) -> Option<Use> {
    let mut info: libc::rusage_info_v4 = unsafe { zeroed() };
    let ok =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut info).cast()) } == 0;
    ok.then(|| Use {
        memory: info.ri_phys_footprint,
        cpu_ns: ticks_to_ns(info.ri_user_time + info.ri_system_time),
    })
}

fn ticks_to_ns(ticks: u64) -> u64 {
    extern "C" {
        fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
    }
    static BASE: std::sync::OnceLock<[u32; 2]> = std::sync::OnceLock::new();
    let [n, d] = *BASE.get_or_init(|| {
        let mut b = [1u32, 1];
        unsafe { mach_timebase_info(&mut b) };
        b
    });
    (ticks as u128 * n as u128 / d.max(1) as u128) as u64
}

/// Memory (as Activity Monitor counts it) and CPU per app, heaviest first.
pub fn heavy(sample: Duration) -> Vec<Value> {
    let procs = list();
    let first: HashMap<i32, Use> = procs
        .iter()
        .filter_map(|p| Some((p.pid, usage(p.pid)?)))
        .collect();
    let start = Instant::now();
    std::thread::sleep(sample);
    let mut apps: HashMap<PathBuf, (u64, u64, u32)> = HashMap::new();
    for p in &procs {
        if let (Some(a), Some(b)) = (first.get(&p.pid), usage(p.pid)) {
            let app = apps.entry(owner(&p.path)).or_default();
            app.0 += b.memory;
            app.1 += b.cpu_ns.saturating_sub(a.cpu_ns);
            app.2 += 1;
        }
    }
    let wall = start.elapsed().as_nanos().max(1) as f64;
    let mut out: Vec<_> = apps.into_iter().collect();
    out.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
    // The 40 largest, and further down only what is keeping the processor busy.
    let mut busy: Vec<u64> = out.iter().map(|(_, v)| v.1).collect();
    busy.sort_by(|a, b| b.cmp(a));
    let least = busy.get(8).copied().unwrap_or(0).max(1);
    out.iter()
        .enumerate()
        .filter(|(i, (_, v))| *i < 40 || v.1 >= least)
        .map(|(_, a)| a)
        .map(|(path, (memory, cpu, count))| {
            let is_app = path.extension().is_some_and(|e| e == "app");
            json!({
                "name": path.file_stem().unwrap_or_default().to_string_lossy(),
                "path": path, "memory": memory, "count": count,
                "cpu": (*cpu as f64 / wall * 1000.0).round() / 10.0,
                "canQuit": is_app && !path.starts_with("/System"),
            })
        })
        .collect()
}

fn sysctl<T>(name: &std::ffi::CStr) -> Option<T> {
    let mut v: T = unsafe { zeroed() };
    let mut n = size_of::<T>();
    let r = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut v).cast(),
            &mut n,
            std::ptr::null_mut(),
            0,
        )
    };
    (r == 0 && n <= size_of::<T>()).then_some(v)
}

pub struct Health {
    pub memory_total: u64,
    /// macOS's own 0 to 100 estimate of how much memory it can still hand out.
    pub memory_free_percent: u32,
    pub swap_used: u64,
    pub disk_total: u64,
    pub disk_free: u64,
    pub cores: u32,
}

pub struct Drive {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub free: u64,
}

/// The Mac's own disk first, then every other disk that can be written to.
/// Uses what macOS already knows, so a sleeping network disk cannot block it.
pub fn drives() -> Vec<Drive> {
    let mut list: Vec<libc::statfs> = vec![unsafe { zeroed() }; 64];
    let bytes = std::mem::size_of_val(&list[..]) as i32;
    let n = unsafe { libc::getfsstat(list.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    list.truncate(n.max(0) as usize);
    let own = std::fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        .find(|e| std::fs::read_link(e.path()).is_ok_and(|to| to.as_os_str() == "/"))
        .map_or("Macintosh HD".into(), |e| {
            e.file_name().to_string_lossy().into_owned()
        });
    let mut out = Vec::new();
    for fs in &list {
        let mount = unsafe { std::ffi::CStr::from_ptr(fs.f_mntonname.as_ptr()) }.to_string_lossy();
        let is_own = mount == "/System/Volumes/Data";
        let flags = fs.f_flags as i32;
        let usable = flags & libc::MNT_LOCAL != 0
            && flags & (libc::MNT_RDONLY | libc::MNT_DONTBROWSE) == 0
            && mount.starts_with("/Volumes/");
        if !is_own && !usable {
            continue;
        }
        let drive = Drive {
            name: if is_own {
                own.clone()
            } else {
                mount["/Volumes/".len()..].into()
            },
            mount: if is_own { "/".into() } else { mount.into() },
            total: fs.f_blocks * fs.f_bsize as u64,
            free: fs.f_bavail * fs.f_bsize as u64,
        };
        out.insert(if is_own { 0 } else { out.len() }, drive);
    }
    out
}

/// The mount point of the disk that holds this path.
pub fn drive_of<'a>(drives: &'a [Drive], path: &std::path::Path) -> &'a str {
    drives
        .iter()
        .find(|d| d.mount != "/" && path.starts_with(&d.mount))
        .map_or("/", |d| &d.mount)
}

/// Cheap enough to call every minute all day.
pub fn health() -> Health {
    let swap: Option<libc::xsw_usage> = sysctl(c"vm.swapusage");
    let mut fs: libc::statfs = unsafe { zeroed() };
    unsafe { libc::statfs(c"/System/Volumes/Data".as_ptr(), &mut fs) };
    Health {
        memory_total: sysctl(c"hw.memsize").unwrap_or(0),
        memory_free_percent: sysctl(c"kern.memorystatus_level").unwrap_or(100),
        swap_used: swap.map_or(0, |s| s.xsu_used),
        disk_total: fs.f_blocks * fs.f_bsize as u64,
        disk_free: fs.f_bavail * fs.f_bsize as u64,
        cores: sysctl(c"hw.ncpu").unwrap_or(1),
    }
}

/// How busy all cores were since the last time this was asked.
fn cpu_percent() -> u32 {
    extern "C" {
        fn mach_host_self() -> u32;
        fn host_statistics(host: u32, flavor: i32, out: *mut u32, count: *mut u32) -> i32;
    }
    static HOST: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    static LAST: std::sync::Mutex<[u32; 4]> = std::sync::Mutex::new([0; 4]);
    const CPU_LOAD: i32 = 3;
    const IDLE: usize = 2;
    let (mut ticks, mut count) = ([0u32; 4], 4u32);
    let host = *HOST.get_or_init(|| unsafe { mach_host_self() });
    if unsafe { host_statistics(host, CPU_LOAD, ticks.as_mut_ptr(), &mut count) } != 0 {
        return 0;
    }
    let mut last = LAST.lock().unwrap();
    let spent: Vec<u64> = ticks
        .iter()
        .zip(*last)
        .map(|(now, then)| now.wrapping_sub(then) as u64)
        .collect();
    *last = ticks;
    let total: u64 = spent.iter().sum();
    ((total - spent[IDLE]) * 100)
        .checked_div(total)
        .unwrap_or(0) as u32
}

impl Health {
    pub fn json(&self) -> Value {
        json!({
            "memoryTotal": self.memory_total, "memoryFree": self.memory_free_percent,
            "swapUsed": self.swap_used, "diskTotal": self.disk_total, "diskFree": self.disk_free,
            "cpu": cpu_percent(), "cores": self.cores,
            "drives": drives().iter().map(|d| json!({
                "name": d.name, "id": d.mount, "total": d.total, "free": d.free,
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_is_the_outermost_app() {
        let o = |p| owner(Path::new(p)).to_string_lossy().into_owned();
        assert_eq!(
            o("/Applications/A.app/Contents/Helper.app/Contents/MacOS/x"),
            "/Applications/A.app"
        );
        assert_eq!(o("/usr/bin/true"), "/usr/bin/true");
    }

    #[test]
    fn open_apps_are_recognised() {
        let r = Running {
            paths: vec!["/h/.cache/uv/bin/x".into()],
            folders: vec![],
            names: vec!["brave browser".into(), "com.app".into(), "code".into()],
        };
        assert!(r.has("BraveSoftware") && r.has("com.app.helper") && r.has("Code"));
        assert!(!r.has("Slack") && !r.has("com.apple.mail"));
        assert!(r.uses(Path::new("/h/.cache/uv")) && !r.uses(Path::new("/h/.cache/uvx")));
    }

    #[test]
    fn own_disk_comes_first_and_paths_find_their_disk() {
        let mut d = drives();
        assert_eq!(d[0].mount, "/");
        assert!(d[0].total > d[0].free && d[0].free > 0);
        d.push(Drive {
            name: "Test".into(),
            mount: "/Volumes/Test disk".into(),
            total: 2,
            free: 1,
        });
        let of = |p: &str| drive_of(&d, std::path::Path::new(p)).to_string();
        assert_eq!(of("/Volumes/Test disk/a/b"), "/Volumes/Test disk");
        assert_eq!(of("/Volumes/Test disk 2/a"), "/");
        assert_eq!(of("/Users/me"), "/");
        assert_eq!(of(""), "/");
    }

    #[test]
    fn sees_itself() {
        let me = usage(std::process::id() as i32).unwrap();
        assert!(me.memory > 100_000);
        let h = health();
        assert!(
            h.memory_total > 1 << 30 && h.disk_total > h.disk_free && h.memory_free_percent <= 100
        );
    }
}
