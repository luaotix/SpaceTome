//! Sensor handles and the system NVML library stay on their acquisition thread.
//! See EXCEPTIONS.md at the repository root for the NVML linking permission.
use super::wide;
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::*,
    System::{Ioctl::*, LibraryLoader::*, Memory::*, IO::DeviceIoControl},
};

use space_monitor_core::{book::Sensors, config::SensorPlan};
mod sampler;
pub use sampler::{Collector, Reading, Trigger};
fn valid(n: f64) -> Option<f64> {
    (1.0..=150.).contains(&n).then_some(n)
}
// Core Temp's public, 4-byte-aligned shared-memory prefix. Never install or load a driver.
fn hottest(b: &[u8]) -> Option<f64> {
    if b.len() < 2686 {
        return None;
    }
    let word = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let cores = word(1536) as usize;
    let cpus = word(1540) as usize;
    if cores == 0 || !(1..=128).contains(&cpus) || cores.checked_mul(cpus)? > 256 {
        return None;
    }
    (0..cores * cpus)
        .filter_map(|i| {
            let mut c = f32::from_bits(word(1544 + i * 4)) as f64;
            if b[2685] != 0 {
                if b[2684] != 0 {
                    c /= 1.8
                }
                c = word(1024 + 4 * (i / cores)) as f64 - c;
            } else if b[2684] != 0 {
                c = (c - 32.) / 1.8
            }
            valid(c)
        })
        .reduce(f64::max)
}
// The producer has no generation counter. Observe just the documented
// fields twice and discard a changing sample rather than averaging it.
const PREFIX: usize = 2686;
unsafe fn core_snapshot(view: *const u8) -> [u8; PREFIX] {
    let mut data = [0; PREFIX];
    // SAFETY: MapViewOfFile returns a page-aligned mapping of PREFIX bytes.
    // Read aligned fields directly, with no shared Rust slice of foreign RAM.
    for at in (1024..2568).step_by(4) {
        let word = std::ptr::read_volatile(view.add(at).cast::<u32>());
        data[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    data[2684] = std::ptr::read_volatile(view.add(2684));
    data[2685] = std::ptr::read_volatile(view.add(2685));
    data
}
fn stable_temperature(mut sample: impl FnMut() -> [u8; PREFIX]) -> Option<f64> {
    let first = sample();
    if first != sample() {
        return None;
    }
    hottest(&first)
}
unsafe fn core_temp() -> Option<f64> {
    for name in [
        r"CoreTempMappingObjectEx",
        r"Global\CoreTempMappingObjectEx",
    ] {
        let f = OpenFileMappingW(FILE_MAP_READ, 0, wide(name).as_ptr());
        if f == 0 {
            continue;
        }
        let view = MapViewOfFile(f, FILE_MAP_READ, 0, 0, PREFIX);
        CloseHandle(f);
        if !view.Value.is_null() {
            let result = stable_temperature(|| core_snapshot(view.Value.cast()));
            UnmapViewOfFile(view);
            return result;
        }
    }
    None
}
unsafe fn disk(id: u32) -> Option<f64> {
    let device = CreateFileW(
        wide(&format!(r"\\.\PhysicalDrive{id}")).as_ptr(),
        0,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        null(),
        OPEN_EXISTING,
        0,
        0,
    );
    if device == INVALID_HANDLE_VALUE {
        return None;
    }
    let query = [StorageDeviceTemperatureProperty as u32, 0, 0];
    let mut bytes = 0;
    let mut out = [0u32; 1024];
    let ok = DeviceIoControl(
        device,
        IOCTL_STORAGE_QUERY_PROPERTY,
        query.as_ptr().cast(),
        12,
        out.as_mut_ptr().cast(),
        4096,
        &mut bytes,
        null_mut(),
    );
    CloseHandle(device);
    if ok == 0 || bytes < 40 {
        return None;
    }
    let d = &*out.as_ptr().cast::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>();
    if d.InfoCount == 0 {
        return None;
    }
    valid(d.TemperatureInfo[0].Temperature as f64)
}

type Device = *mut std::ffi::c_void;
struct Nvidia {
    dll: HMODULE,
    device: Device,
    temp: unsafe extern "C" fn(Device, u32, *mut u32) -> i32,
    usage: unsafe extern "C" fn(Device, *mut [u32; 2]) -> i32,
    close: unsafe extern "C" fn() -> i32,
}
impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe {
            (self.close)();
            FreeLibrary(self.dll);
        }
    }
}
impl Nvidia {
    unsafe fn open() -> Option<Self> {
        let dll = LoadLibraryExW(wide("nvml.dll").as_ptr(), 0, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if dll == 0 {
            return None;
        }
        let result = (|| {
            let sym = |s: &[u8]| GetProcAddress(dll, s.as_ptr());
            let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(sym(b"nvmlInit_v2\0")?);
            let get: unsafe extern "C" fn(u32, *mut Device) -> i32 =
                std::mem::transmute(sym(b"nvmlDeviceGetHandleByIndex_v2\0")?);
            let temp = std::mem::transmute(sym(b"nvmlDeviceGetTemperature\0")?);
            let usage = std::mem::transmute(sym(b"nvmlDeviceGetUtilizationRates\0")?);
            let close: unsafe extern "C" fn() -> i32 = std::mem::transmute(sym(b"nvmlShutdown\0")?);
            if init() != 0 {
                return None;
            }
            let mut device = null_mut();
            if get(0, &mut device) != 0 {
                close();
                return None;
            }
            Some(Self {
                dll,
                device,
                temp,
                usage,
                close,
            })
        })();
        if result.is_none() {
            FreeLibrary(dll);
        }
        result
    }
    unsafe fn read(&self, s: &mut Sensors, plan: SensorPlan) {
        let mut temp = 0;
        let mut usage = [0u32; 2];
        if plan.gpu && (self.temp)(self.device, 0, &mut temp) == 0 {
            s.gpu = valid(temp as f64);
        }
        if plan.load && (self.usage)(self.device, &mut usage) == 0 && usage[0] <= 100 {
            s.load = Some(usage[0] as f64);
        }
    }
}
#[derive(Default)]
struct Probes {
    nv: Option<Nvidia>,
    retry_gpu: Option<Instant>,
    disks: Vec<u32>,
    discover: Option<Instant>,
    values: Sensors,
}
impl Probes {
    unsafe fn measure(&mut self, request: sampler::Request) -> Sensors {
        let sampler::Request { at, plan, disk_due } = request;
        let s = &mut self.values;
        s.cpu = if plan.cpu { core_temp() } else { None };
        s.gpu = None;
        s.load = None;
        if plan.gpu || plan.load {
            if self.nv.is_none() && self.retry_gpu.is_none_or(|t| at >= t) {
                self.nv = Nvidia::open();
                self.retry_gpu = Some(at + Duration::from_secs(60));
            }
            if let Some(dev) = &self.nv {
                dev.read(s, plan);
                if s.gpu.is_none() && s.load.is_none() {
                    self.nv = None;
                }
            }
        } else {
            self.nv = None;
            self.retry_gpu = None;
        }
        if !plan.disk {
            self.disks.clear();
            self.discover = None;
            s.disks.clear();
            s.disk = None;
        } else if disk_due {
            let discover = self.discover.is_none_or(|t| at >= t);
            if discover {
                self.disks = (0..32).collect();
                self.discover = Some(at + Duration::from_secs(600));
            }
            s.disks.clear();
            s.disk = None;
            for &id in &self.disks {
                if let Some(c) = disk(id) {
                    s.disk = Some(s.disk.unwrap_or(c).max(c));
                    s.disks.push(id);
                }
            }
            if discover {
                self.disks.clone_from(&s.disks);
            }
        }
        s.clone()
    }
}

#[test]
fn cpu_mapping() {
    let mut bytes = [0u8; 2686];
    bytes[1536] = 2;
    bytes[1540] = 1;
    bytes[1544..1548].copy_from_slice(&62f32.to_le_bytes());
    bytes[1548..1552].copy_from_slice(&67f32.to_le_bytes());
    assert_eq!(stable_temperature(|| bytes), Some(67.));
    let mut changed = bytes;
    changed[1544..1548].copy_from_slice(&87f32.to_le_bytes());
    let mut samples = [bytes, changed].into_iter();
    assert_eq!(stable_temperature(|| samples.next().unwrap()), None);
    let mut aligned = [0u32; PREFIX.div_ceil(4)];
    for (i, chunk) in bytes.chunks(4).enumerate() {
        for (n, b) in chunk.iter().enumerate() {
            aligned[i] |= u32::from(*b) << (n * 8);
        }
    }
    assert_eq!(unsafe { core_snapshot(aligned.as_ptr().cast()) }, bytes);
    bytes[1024] = 100;
    bytes[2685] = 1;
    assert_eq!(hottest(&bytes), Some(38.));
    bytes[1540] = 255;
    assert_eq!(hottest(&bytes), None);
}
#[test]
#[ignore = "Read-only check against current devices"]
fn local_sensors() {
    let plan = space_monitor_core::config::Settings::default().sensor_plan(false, false);
    let s = unsafe {
        Probes::default().measure(sampler::Request {
            at: Instant::now(),
            plan,
            disk_due: true,
        })
    };
    println!("{s:?}");
}
