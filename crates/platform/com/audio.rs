//! Core Audio playback only. COM interfaces stay on the acquiring worker.
//! Prefixes from mmdeviceapi.h, audiopolicy.h, audioclient.h and endpointvolume.h.
use super::*;
use windows_sys::Win32::{
    System::Com::{
        CoCreateInstance, CoTaskMemFree,
        StructuredStorage::{PropVariantClear, PropVariantToStringAlloc, PROPVARIANT},
        CLSCTX_ALL,
    },
    UI::Shell::PropertiesSystem::PROPERTYKEY,
};

const ENUM_CLASS: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const ENUM: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
const MANAGER: GUID = GUID::from_u128(0x77aa99a0_1bd6_484f_8bc7_2c654c9a9b6f);
const CONTROL: GUID = GUID::from_u128(0xbfb7ff88_7239_4fc9_8fa2_07c950be9c6d);
const SIMPLE: GUID = GUID::from_u128(0x87ce5498_68d6_44e5_9215_6da47ef883d8);
const ENDPOINT: GUID = GUID::from_u128(0x5cdf2c82_841e_4546_9722_0cf74078229a);
const METER: GUID = GUID::from_u128(0xc02216f6_8c67_4b5b_9d00_d008e73e0064);
const FRIENDLY: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

type Skip = *const c_void;
type GetText = unsafe extern "system" fn(Raw, *mut *mut u16) -> i32;
type GetLevel = unsafe extern "system" fn(Raw, *mut f32) -> i32;
type PutLevel = unsafe extern "system" fn(Raw, f32, *const GUID) -> i32;
type PutMute = unsafe extern "system" fn(Raw, i32, *const GUID) -> i32;
#[repr(C)]
struct Enumerator {
    base: Unknown,
    list: Skip,
    default: unsafe extern "system" fn(Raw, i32, i32, Out) -> i32,
}
#[repr(C)]
struct Device {
    base: Unknown,
    activate: unsafe extern "system" fn(Raw, *const GUID, u32, *const PROPVARIANT, Out) -> i32,
    properties: unsafe extern "system" fn(Raw, u32, Out) -> i32,
    id: GetText,
}
#[repr(C)]
struct Store {
    base: Unknown,
    count: Skip,
    at: Skip,
    value: unsafe extern "system" fn(Raw, *const PROPERTYKEY, *mut PROPVARIANT) -> i32,
}
#[repr(C)]
struct Manager {
    base: Unknown,
    control: Skip,
    volume: unsafe extern "system" fn(Raw, *const GUID, u32, Out) -> i32,
    sessions: GetObject,
}
#[repr(C)]
struct Sessions {
    base: Unknown,
    count: GetInt,
    session: unsafe extern "system" fn(Raw, i32, Out) -> i32,
}
#[repr(C)]
struct Control {
    base: Unknown,
    state: GetInt,
    name: GetText,
    set_name: Skip,
    icon: GetText,
    set_icon: Skip,
    group: Skip,
    set_group: Skip,
    register: Skip,
    unregister: Skip,
    id: Skip,
    instance: GetText,
    pid: unsafe extern "system" fn(Raw, *mut u32) -> i32,
    system: unsafe extern "system" fn(Raw) -> i32,
}
#[repr(C)]
struct Simple {
    base: Unknown,
    set: PutLevel,
    get: GetLevel,
    mute: PutMute,
    muted: GetInt,
}
#[repr(C)]
struct Endpoint {
    base: Unknown,
    register: Skip,
    unregister: Skip,
    channels: Skip,
    set_db: Skip,
    set: PutLevel,
    get_db: Skip,
    get: GetLevel,
    channel_methods: [Skip; 4],
    mute: PutMute,
    muted: GetInt,
}
#[repr(C)]
struct Meter {
    base: Unknown,
    peak: GetLevel,
}

struct TaskText(*mut u16);
impl Drop for TaskText {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(self.0.cast()) }
    }
}
struct Property(PROPVARIANT);
impl Drop for Property {
    fn drop(&mut self) {
        unsafe {
            PropVariantClear(&mut self.0);
        }
    }
}
unsafe fn text(call: impl FnOnce(*mut *mut u16) -> i32) -> Result<String> {
    let mut guard = TaskText(null_mut());
    require(call(&mut guard.0) >= 0 && !guard.0.is_null())?;
    let p = guard.0;
    let mut len = 0;
    while *p.add(len) != 0 {
        len += 1;
    }
    Ok(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)))
}
impl Com<Device> {
    unsafe fn activate<T>(&self, iid: &GUID) -> Result<Com<T>> {
        Com::take(|out| (self.table().activate)(self.raw(), iid, CLSCTX_ALL, null(), out))
    }
    unsafe fn name(&self) -> Result<String> {
        let store: Com<Store> = Com::take(|out| (self.table().properties)(self.raw(), 0, out))?;
        let mut prop = Property(std::mem::zeroed());
        require((store.table().value)(store.raw(), &FRIENDLY, &mut prop.0) >= 0)?;
        text(|out| PropVariantToStringAlloc(&prop.0, out))
    }
}

pub struct Playback {
    pub id: String,
    pub name: String,
    pub master: Volume,
    manager: Com<Manager>,
    enumerator: Com<Enumerator>,
}
/// Minimal identity for an audible session. Background sampling never
/// resolves the mixer label, icon path or session instance string.
pub struct Audible {
    pub pid: u32,
    pub system: bool,
}
pub struct Session {
    pub instance: String,
    pub name: String,
    pub icon_path: String,
    pub active: bool,
    pub pid: u32,
    pub system: bool,
    pub volume: Volume,
}
enum Target {
    Device(Com<Endpoint>),
    App(Com<Simple>),
}
pub struct Volume {
    target: Target,
    meter: Option<Com<Meter>>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    pub percent: u8,
    pub muted: bool,
    /// Linear amplitude. Even peaks below 0.5% are useful to a visual meter.
    pub peak: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Level(u8),
    Mute(bool),
}

impl Com<Meter> {
    fn signal(&self) -> Option<f32> {
        let mut peak = 0.;
        let hr = unsafe { (self.table().peak)(self.raw(), &mut peak) };
        (hr >= 0 && peak.is_finite()).then(|| peak.clamp(0., 1.))
    }
}

impl Volume {
    /// A cheap gate for the background sampler. Missing meters are distinct
    /// from a measured zero. No volume or mute RPCs on the silent path.
    pub fn signal(&self) -> Option<f32> {
        self.meter.as_ref()?.signal()
    }

    pub fn audible(&self, floor: f32) -> Option<bool> {
        if self.signal()? <= floor {
            return Some(false);
        }
        self.enabled().ok()
    }

    fn enabled(&self) -> Result<bool> {
        let (level, muted) = self.controls()?;
        Ok(!muted && Self::percent(level) > 0)
    }

    pub fn read(&self) -> Result<Level> {
        let (level, muted) = self.controls()?;
        let peak = if !muted && level > 0. {
            self.signal().unwrap_or_default()
        } else {
            0.
        };
        Ok(Level {
            percent: Self::percent(level),
            muted,
            peak,
        })
    }

    fn percent(level: f32) -> u8 {
        (level.clamp(0., 1.) * 100.).round() as u8
    }

    fn controls(&self) -> Result<(f32, bool)> {
        let (p, get, muted) = match &self.target {
            Target::Device(c) => (c.raw(), c.table().get, c.table().muted),
            Target::App(c) => (c.raw(), c.table().get, c.table().muted),
        };
        unsafe {
            let (mut v, mut mute) = (0., 0);
            require(get(p, &mut v) >= 0 && muted(p, &mut mute) >= 0)?;
            Ok((v, mute != 0))
        }
    }
    pub fn apply(&self, change: Change) -> Result<()> {
        let (p, set, mute) = match &self.target {
            Target::Device(c) => (c.raw(), c.table().set, c.table().mute),
            Target::App(c) => (c.raw(), c.table().set, c.table().mute),
        };
        unsafe {
            require(
                match change {
                    Change::Level(v) => set(p, f32::from(v.min(100)) / 100., null()),
                    Change::Mute(m) => mute(p, m.into(), null()),
                } >= 0,
            )
        }
    }
}

unsafe fn default_device(e: &Com<Enumerator>) -> Result<Com<Device>> {
    // eRender, eMultimedia
    Com::take(|out| (e.table().default)(e.raw(), 0, 1, out))
}
impl Playback {
    pub fn connect() -> Result<Self> {
        unsafe {
            let enumerator =
                Com::take(|out| CoCreateInstance(&ENUM_CLASS, null_mut(), CLSCTX_ALL, &ENUM, out))?;
            let d = default_device(&enumerator)?;
            Ok(Self {
                enumerator,
                id: text(|out| (d.table().id)(d.raw(), out))?,
                name: d.name().unwrap_or_else(|_| "默认输出设备".into()),
                master: Volume {
                    target: Target::Device(d.activate(&ENDPOINT)?),
                    meter: d.activate(&METER).ok(),
                },
                manager: d.activate(&MANAGER)?,
            })
        }
    }
    pub fn is_default(&self) -> bool {
        unsafe {
            default_device(&self.enumerator)
                .and_then(|d| text(|out| (d.table().id)(d.raw(), out)))
                .is_ok_and(|id| id == self.id)
        }
    }
    fn enumerate<T>(
        &self,
        mut sample: impl FnMut(Com<Control>, bool) -> Option<T>,
    ) -> Result<Vec<T>> {
        unsafe {
            let m = &self.manager;
            let list: Com<Sessions> = Com::take(|out| (m.table().sessions)(m.raw(), out))?;
            let count = list.int(list.table().count)?;
            Ok((0..count)
                .filter_map(|i| {
                    // GetSession returns the base interface. Query before accessing Control2.
                    let base: Com<Unknown> =
                        Com::take(|out| (list.table().session)(list.raw(), i, out)).ok()?;
                    let c: Com<Control> = base.query(&CONTROL).ok()?;
                    let state = c.int(c.table().state).ok()?;
                    if !matches!(state, 0 | 1) {
                        return None;
                    }
                    sample(c, state == 1)
                })
                .collect())
        }
    }
    pub fn sessions(&self) -> Result<Vec<Session>> {
        self.enumerate(|c, active| unsafe {
            let t = c.table();
            let p = c.raw();
            let Audible { pid, system } = c.identity();
            Some(Session {
                instance: text(|out| (t.instance)(p, out)).ok()?,
                name: text(|out| (t.name)(p, out)).unwrap_or_default(),
                icon_path: text(|out| (t.icon)(p, out)).unwrap_or_default(),
                active,
                pid,
                system,
                volume: Volume {
                    target: Target::App(c.query(&SIMPLE).ok()?),
                    meter: c.query(&METER).ok(),
                },
            })
        })
    }
    pub fn audible_sessions(&self, floor: f32) -> Result<Vec<Audible>> {
        self.enumerate(|c, _| unsafe {
            // A short notification can finish between enumerations. Keep a
            // recent peak even when the session has just become inactive.
            if c.query::<Meter>(&METER).ok()?.signal()? <= floor {
                return None;
            }
            let level = Volume {
                target: Target::App(c.query(&SIMPLE).ok()?),
                meter: None,
            };
            level.enabled().ok()?.then(|| c.identity())
        })
    }
}
impl Com<Control> {
    unsafe fn identity(&self) -> Audible {
        let mut pid = 0;
        if (self.table().pid)(self.raw(), &mut pid) < 0 {
            pid = 0;
        }
        Audible {
            pid,
            system: (self.table().system)(self.raw()) == 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_vtable_prefixes_match_sdk_slots() {
        use std::mem::{offset_of, size_of};
        let slot = size_of::<Raw>();
        macro_rules! layout {
            ($ty:ty, $len:expr, $($field:ident = $index:expr),+) => {{
                assert_eq!(size_of::<$ty>(), $len * slot, stringify!($ty));
                $(assert_eq!(offset_of!($ty, $field), $index * slot, stringify!($ty.$field));)+
            }};
        }
        assert_eq!(size_of::<Unknown>(), 3 * slot);
        layout!(Enumerator, 5, default = 4);
        layout!(Device, 6, activate = 3, properties = 4, id = 5);
        layout!(Store, 6, value = 5);
        layout!(Manager, 6, volume = 4, sessions = 5);
        layout!(Sessions, 5, count = 3, session = 4);
        layout!(
            Control,
            16,
            state = 3,
            name = 4,
            icon = 6,
            instance = 13,
            pid = 14,
            system = 15
        );
        layout!(Simple, 7, set = 3, get = 4, mute = 5, muted = 6);
        layout!(Endpoint, 16, set = 7, get = 9, mute = 14, muted = 15);
        layout!(Meter, 4, peak = 3);
    }
    #[test]
    #[ignore = "requires Core Audio, changes only a new empty process-private session"]
    fn private_session_roundtrip() {
        let _apt = Apartment::multithreaded().unwrap();
        unsafe {
            let manager = Playback::connect().unwrap().manager;
            let mut id = std::mem::zeroed();
            assert_eq!(windows_sys::Win32::System::Com::CoCreateGuid(&mut id), 0);
            // Non-null, fresh GUID and no cross-process flag. No playback stream.
            let simple: Com<Simple> =
                Com::take(|out| (manager.table().volume)(manager.raw(), &id, 0, out)).unwrap();
            let private = Volume {
                target: Target::App(simple),
                meter: None,
            };
            let prior = private.read().unwrap();
            for percent in [21, 54, 0, 100, prior.percent] {
                private.apply(Change::Level(percent)).unwrap();
                assert_eq!(private.read().unwrap().percent, percent);
            }
            for mute in [!prior.muted, prior.muted] {
                private.apply(Change::Mute(mute)).unwrap();
                assert_eq!(private.read().unwrap().muted, mute);
            }
        }
    }
    #[test]
    #[ignore = "read-only probe on a host with a playback device"]
    fn playback_read_only() {
        let _apt = Apartment::multithreaded().unwrap();
        let device = Playback::connect().unwrap();
        assert!(!device.name.is_empty() && device.is_default());
        assert!(device.master.read().unwrap().percent <= 100);
        let _ = device.master.audible(0.00001);
        let _ = device.audible_sessions(0.00001).unwrap();
        let sessions = device.sessions().unwrap();
        let readable = sessions.iter().filter(|s| s.volume.read().is_ok()).count();
        println!(
            "Playback endpoint readable, {} of {} sessions readable",
            readable,
            sessions.len()
        );
        assert!(sessions.is_empty() || readable > 0);
    }
}
