//! Live readings for the menu bar panel: memory, processor, heat, network and
//! connected devices. Nothing here runs unless the panel is open.

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_foundation::{ns_string, NSDictionary, NSNumber, NSString};
use serde_json::Value;
use std::ffi::{c_void, CStr};
use std::net::{IpAddr, UdpSocket};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOHIDEventSystemClientCreate(a: *const c_void) -> *mut AnyObject;
    fn IOHIDEventSystemClientSetMatching(c: *const AnyObject, d: *const AnyObject) -> i32;
    fn IOHIDEventSystemClientCopyServices(c: *const AnyObject) -> *mut AnyObject;
    fn IOHIDServiceClientCopyProperty(s: *const AnyObject, k: *const AnyObject) -> *mut AnyObject;
    fn IOHIDServiceClientCopyEvent(s: *const AnyObject, t: i64, o: i32, x: i64) -> *mut AnyObject;
    fn IOHIDEventGetFloatValue(e: *const AnyObject, field: i32) -> f64;
}
extern "C" {
    fn mach_host_self() -> u32;
    static mach_task_self_: u32;
    fn vm_deallocate(task: u32, at: usize, size: usize) -> i32;
    fn host_processor_info(h: u32, f: i32, n: *mut u32, out: *mut *mut u32, c: *mut u32) -> i32;
    fn host_statistics64(host: u32, flavor: i32, out: *mut c_void, count: *mut u32) -> i32;
}

/// The chip's own heat sensors.
pub struct Heat {
    chip: Vec<Retained<AnyObject>>,
    disk: Vec<Retained<AnyObject>>,
    _client: Option<Retained<AnyObject>>,
}

impl Heat {
    pub fn new() -> Self {
        let (mut chip, mut disk) = (Vec::new(), Vec::new());
        let client = unsafe { Retained::from_raw(IOHIDEventSystemClientCreate(std::ptr::null())) };
        if let Some(c) = &client {
            // Apple's sensor page, temperature sensors.
            let want = NSDictionary::from_slices(
                &[ns_string!("PrimaryUsagePage"), ns_string!("PrimaryUsage")],
                &[&*NSNumber::new_i32(0xff00), &*NSNumber::new_i32(5)],
            );
            let want: *const _ = &*want;
            unsafe { IOHIDEventSystemClientSetMatching(&**c, want.cast()) };
            let all = unsafe { Retained::from_raw(IOHIDEventSystemClientCopyServices(&**c)) };
            let all = all.and_then(|a| a.downcast::<objc2_foundation::NSArray>().ok());
            for s in all.iter().flat_map(|a| a.iter()) {
                let key: *const NSString = ns_string!("Product");
                let name =
                    unsafe { Retained::from_raw(IOHIDServiceClientCopyProperty(&*s, key.cast())) };
                let name = name
                    .and_then(|n| n.downcast::<NSString>().ok())
                    .map_or(String::new(), |n| n.to_string());
                if name.contains("tdie") || name.contains("MTR Temp") {
                    chip.push(s);
                } else if name.starts_with("NAND") {
                    disk.push(s);
                }
            }
        }
        Heat {
            chip,
            disk,
            _client: client,
        }
    }

    /// The hottest reading in Celsius, for the chip and the built-in disk.
    pub fn read(&self) -> (Option<f64>, Option<f64>) {
        const TEMPERATURE: i64 = 15;
        let hottest = |of: &[Retained<AnyObject>]| {
            of.iter()
                .filter_map(|s| unsafe {
                    let e =
                        Retained::from_raw(IOHIDServiceClientCopyEvent(&**s, TEMPERATURE, 0, 0))?;
                    Some(IOHIDEventGetFloatValue(&*e, (TEMPERATURE as i32) << 16))
                })
                .filter(|t| (1. ..130.).contains(t))
                .reduce(f64::max)
        };
        autoreleasepool(|_| (hottest(&self.chip), hottest(&self.disk)))
    }
}

#[derive(Clone, Copy, Default)]
pub struct Memory {
    pub total: u64,
    pub apps: u64,
    pub wired: u64,
    pub squeezed: u64,
}
impl Memory {
    pub fn free(&self) -> u64 {
        self.total
            .saturating_sub(self.apps + self.wired + self.squeezed)
    }
}

/// The same split Activity Monitor shows.
pub fn memory(total: u64) -> Memory {
    let mut v: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = (std::mem::size_of_val(&v) / 4) as u32;
    const VM_INFO64: i32 = 4;
    let out: *mut libc::vm_statistics64 = &mut v;
    if unsafe { host_statistics64(host(), VM_INFO64, out.cast(), &mut count) } != 0 {
        return Memory::default();
    }
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
    Memory {
        total,
        apps: u64::from(v.internal_page_count).saturating_sub(u64::from(v.purgeable_count)) * page,
        wired: u64::from(v.wire_count) * page,
        squeezed: u64::from(v.compressor_page_count) * page,
    }
}

fn host() -> u32 {
    static HOST: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *HOST.get_or_init(|| unsafe { mach_host_self() })
}

fn number(name: &CStr) -> Option<i32> {
    let (mut v, mut size) = (0i32, 4usize);
    let out: *mut i32 = &mut v;
    let bad = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            out.cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (bad == 0).then_some(v)
}

/// Ticks of every core: user, system, idle, nice.
pub fn cores() -> Vec<[u32; 4]> {
    let (mut n, mut count, mut at) = (0u32, 0u32, std::ptr::null_mut::<u32>());
    const CPU_LOAD: i32 = 2;
    if unsafe { host_processor_info(host(), CPU_LOAD, &mut n, &mut at, &mut count) } != 0 {
        return Vec::new();
    }
    let all = unsafe { std::slice::from_raw_parts(at, count as usize) };
    let out = all
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
    unsafe { vm_deallocate(mach_task_self_, at as usize, count as usize * 4) };
    out
}

/// How busy each core was between two readings, from 0 to 1.
pub fn busy(then: &[[u32; 4]], now: &[[u32; 4]]) -> Vec<f64> {
    then.iter()
        .zip(now)
        .map(|(a, b)| {
            let d: Vec<f64> = (0..4).map(|i| f64::from(b[i].wrapping_sub(a[i]))).collect();
            let all: f64 = d.iter().sum();
            if all > 0. {
                1. - d[2] / all
            } else {
                0.
            }
        })
        .collect()
}

/// Seconds since the Mac was started.
pub fn awake() -> u64 {
    let mut t: libc::timeval = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of_val(&t);
    let out: *mut libc::timeval = &mut t;
    let null = std::ptr::null_mut();
    unsafe { libc::sysctlbyname(c"kern.boottime".as_ptr(), out.cast(), &mut size, null, 0) };
    let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
    now.saturating_sub(t.tv_sec as u64)
}

/// Bytes since the counters began, for the connection in use.
pub struct Net {
    pub port: String,
    pub address: String,
    pub down: u32,
    pub up: u32,
}

pub fn net() -> Option<Net> {
    // Choosing a route for a UDP socket sends nothing at all.
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let IpAddr::V4(mine) = s.local_addr().ok()?.ip() else {
        return None;
    };
    let mut first = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut first) } != 0 {
        return None;
    }
    let mut all = Vec::new();
    let mut at = first;
    while let Some(a) = unsafe { at.as_ref() } {
        if !a.ifa_addr.is_null() {
            all.push(a);
        }
        at = a.ifa_next;
    }
    let name = |a: &libc::ifaddrs| unsafe { CStr::from_ptr(a.ifa_name) }.to_owned();
    let family = |a: &libc::ifaddrs| i32::from(unsafe { (*a.ifa_addr).sa_family });
    let port = all
        .iter()
        .find(|a| {
            family(a) == libc::AF_INET && {
                let ip = unsafe { &*a.ifa_addr.cast::<libc::sockaddr_in>() };
                ip.sin_addr.s_addr == u32::from_ne_bytes(mine.octets())
            }
        })
        .map(|a| name(a));
    let found = port.and_then(|p| {
        let link = all
            .iter()
            .find(|a| family(a) == libc::AF_LINK && !a.ifa_data.is_null() && name(a) == p)?;
        let d = unsafe { &*link.ifa_data.cast::<libc::if_data>() };
        Some(Net {
            port: p.to_string_lossy().into_owned(),
            address: mine.to_string(),
            down: d.ifi_ibytes,
            up: d.ifi_obytes,
        })
    });
    unsafe { libc::freeifaddrs(first) };
    found
}

#[derive(Clone)]
pub struct Device {
    pub name: String,
    pub kind: String,
    pub battery: Option<String>,
}

/// Things that hardly change, read once when the panel opens.
#[derive(Clone, Default)]
pub struct About {
    pub model: String,
    pub chip: String,
    pub devices: Vec<Device>,
    /// What each network port is called, like en0 and Ethernet.
    pub ports: Vec<(String, String)>,
    pub disk_ok: Option<bool>,
}

fn output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .map_or(String::new(), |o| {
            String::from_utf8_lossy(&o.stdout).into_owned()
        })
}

pub fn about() -> About {
    let ports = std::thread::spawn(|| {
        ports_from(&output(
            "/usr/sbin/networksetup",
            &["-listallhardwareports"],
        ))
    });
    let disk = std::thread::spawn(|| {
        let text = output("/usr/sbin/diskutil", &["info", "disk0"]);
        let line = text.lines().find(|l| l.contains("SMART Status"))?;
        match line.split(':').nth(1)?.trim() {
            "Verified" => Some(true),
            "Failing" => Some(false),
            _ => None,
        }
    });
    let text = output(
        "/usr/sbin/system_profiler",
        &["-json", "SPBluetoothDataType", "SPHardwareDataType"],
    );
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    let mac = &v["SPHardwareDataType"][0];
    About {
        model: mac["machine_name"].as_str().unwrap_or("Mac").into(),
        chip: mac["chip_type"].as_str().unwrap_or_default().into(),
        devices: devices_from(&v),
        ports: ports.join().unwrap_or_default(),
        disk_ok: disk.join().ok().flatten(),
    }
}

fn ports_from(text: &str) -> Vec<(String, String)> {
    let mut name = "";
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("Hardware Port: ") {
            name = n;
        } else if let Some(d) = line.strip_prefix("Device: ") {
            out.push((d.to_string(), name.to_string()));
        }
    }
    out
}

fn devices_from(v: &Value) -> Vec<Device> {
    let list = v["SPBluetoothDataType"][0]["device_connected"].as_array();
    list.into_iter()
        .flatten()
        .filter_map(|d| d.as_object()?.iter().next())
        .map(|(name, d)| Device {
            name: name.clone(),
            kind: d["device_minorType"].as_str().unwrap_or_default().into(),
            battery: ["device_batteryLevelMain", "device_batteryLevelLeft"]
                .iter()
                .find_map(|k| Some(d[*k].as_str()?.to_string())),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Speed {
    pub down: f64,
    pub up: f64,
    pub delay: Option<f64>,
}

/// The servers behind the speed test that is part of macOS.
const SPEED: &str = "https://mensura.cdn-apple.com/api/v1/gm/";

/// Measures the line with Apple's servers, in a few seconds. Only ever run on
/// a click. `tell` hears every new figure while it runs.
pub fn speed_test(tell: impl Fn(Speed)) -> Option<Speed> {
    let mut s = Speed {
        delay: Some(delay()?),
        ..Speed::default()
    };
    tell(s);
    let large = format!("{SPEED}large");
    s.down = flow(&[&large], |n| n.down, |v| tell(Speed { down: v, ..s }))?;
    let slurp = format!("{SPEED}slurp");
    let up = ["-X", "POST", "-T", "/dev/zero", &slurp];
    s.up = flow(&up, |n| n.up, |v| tell(Speed { up: v, ..s }))?;
    Some(s)
}

/// Fills the line with several transfers at once and reads what passes the
/// network port, in Mbit/s. Ends as soon as the figure stands still.
fn flow(args: &[&str], count: impl Fn(&Net) -> u32, tell: impl Fn(f64)) -> Option<f64> {
    struct Pumps(Vec<std::process::Child>);
    impl Drop for Pumps {
        fn drop(&mut self) {
            for p in &mut self.0 {
                let _ = p.kill();
                let _ = p.wait();
            }
        }
    }
    let _pumps = Pumps(
        (0..8)
            .filter_map(|_| {
                Command::new("/usr/bin/curl")
                    .args(["-s", "-m", "8", "-o", "/dev/null"])
                    .args(args)
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok()
            })
            .collect(),
    );
    let start = Instant::now();
    let (mut at, mut was) = (start, count(&net()?));
    let mut seen: Vec<f64> = Vec::new();
    while start.elapsed() < Duration::from_millis(6500) {
        std::thread::sleep(Duration::from_millis(80));
        let (now, is) = (Instant::now(), count(&net()?));
        // About 5% of what passes the port is packaging, not data.
        let rate = f64::from(is.wrapping_sub(was)) * 8. * 0.95 / 1e6 / (now - at).as_secs_f64();
        (at, was) = (now, is);
        // Until the first real data arrives there is nothing to measure.
        if seen.is_empty() && rate < 0.3 {
            continue;
        }
        seen.push(rate);
        tell(middle(&seen));
        if settled(&seen) || seen.len() >= 24 {
            break;
        }
    }
    (seen.len() >= 4).then(|| middle(&seen))
}

/// The middle one of the latest figures, so a single jump does not count.
fn middle(seen: &[f64]) -> f64 {
    let mut last = seen[seen.len() - seen.len().div_ceil(2).min(5)..].to_vec();
    last.sort_by(f64::total_cmp);
    last[last.len() / 2]
}

/// Five figures in a row that hardly differ. A line that is still speeding up
/// does not pass.
fn settled(seen: &[f64]) -> bool {
    let Some(last) = seen.len().checked_sub(5).map(|n| &seen[n..]) else {
        return false;
    };
    let (low, high) = last
        .iter()
        .fold((f64::MAX, 0f64), |(l, h), v| (l.min(*v), h.max(*v)));
    seen.len() >= 7 && low > high * 0.9
}

/// The quickest of a few connections to the same servers, in milliseconds.
/// The tool's own figure is taken while the line is still busy.
pub fn delay() -> Option<f64> {
    use std::net::ToSocketAddrs;
    let to = ("mensura.cdn-apple.com", 443)
        .to_socket_addrs()
        .ok()?
        .next()?;
    (0..5)
        .filter_map(|_| {
            let t = Instant::now();
            std::net::TcpStream::connect_timeout(&to, Duration::from_secs(2)).ok()?;
            Some(t.elapsed().as_secs_f64() * 1000.)
        })
        .reduce(f64::min)
}

/// Asks for memory in a throwaway process, so macOS packs away what apps are
/// not using and tells them to drop spare copies. Returns the gain in bytes.
pub fn free_memory(total: u64) -> Option<u64> {
    let before = memory(total).free();
    let me = std::env::current_exe().ok()?;
    let ok = Command::new(me).arg("squeeze").status().ok()?.success();
    std::thread::sleep(Duration::from_millis(1500));
    ok.then(|| memory(total).free().saturating_sub(before))
}

/// The throwaway process. It stops at macOS's first sign of pressure, after a
/// few seconds, or when the disk could not hold what gets moved out.
pub fn squeeze() -> bool {
    const STEP: usize = 32 << 20;
    let pressure = || number(c"kern.memorystatus_vm_pressure_level").unwrap_or(4);
    let left = || number(c"kern.memorystatus_level").unwrap_or(0);
    let h = crate::procs::health();
    if pressure() > 1 || left() < 15 || h.disk_free < 8_000_000_000 {
        return false;
    }
    // Past what is free, so that idle app memory gets packed away too.
    let m = memory(h.memory_total);
    let most = (m.free() + m.apps / 2) as usize;
    let start = Instant::now();
    let mut held: Vec<Vec<u8>> = Vec::new();
    while held.len() * STEP < most
        && pressure() == 1
        && left() > 12
        && start.elapsed() < Duration::from_secs(8)
    {
        let mut block = vec![0u8; STEP];
        for (i, page) in block.chunks_mut(16384).enumerate() {
            page[0] = i as u8 | 1;
        }
        held.push(std::hint::black_box(block));
        std::thread::sleep(Duration::from_millis(4));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_mac_says() {
        let ports = ports_from("\nHardware Port: Ethernet\nDevice: en0\nEthernet Address: x\n");
        assert_eq!(ports, [("en0".to_string(), "Ethernet".to_string())]);
        let v = serde_json::json!({"SPBluetoothDataType": [{"device_connected": [
            {"Mouse A": {"device_minorType": "Mouse", "device_batteryLevelMain": "80%"}}]}]});
        let d = devices_from(&v);
        assert_eq!(
            (d[0].name.as_str(), d[0].battery.as_deref()),
            ("Mouse A", Some("80%"))
        );
        let steady = [300., 700., 930., 950., 940., 945., 950., 938., 941.];
        assert!(settled(&steady) && !settled(&steady[..6]));
        assert!((930. ..=950.).contains(&middle(&steady)));
        // Still climbing, or jumping about.
        assert!(!settled(&[10., 20., 40., 60., 80., 100., 120., 140., 160.]));
    }

    #[test]
    fn memory_adds_up() {
        let total = crate::procs::health().memory_total;
        let m = memory(total);
        assert!(m.wired > 0 && m.apps > 0 && m.free() < total);
        assert!(awake() > 60);
        assert!(!cores().is_empty());
        assert_eq!(busy(&[[0, 0, 0, 0]], &[[25, 25, 50, 0]]), [0.5]);
    }
}
