//! Shared native font selection for the tray, its editors and other host
//! views. Keep the requested family in preferences, even on a PC without it.
use super::*;
use std::mem::size_of;

struct Families {
    installed: Vec<String>,
    system: String,
}
thread_local! {static CACHE:RefCell<Option<Families>>=const{RefCell::new(None)};}

fn family(lf: &LOGFONTW) -> String {
    let name = &lf.lfFaceName;
    String::from_utf16_lossy(&name[..name.iter().position(|&v| v == 0).unwrap_or(name.len())])
}

fn system_face() -> String {
    unsafe {
        let mut m: NONCLIENTMETRICSW = zeroed();
        m.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
        if SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            m.cbSize,
            (&mut m as *mut NONCLIENTMETRICSW).cast(),
            0,
        ) != 0
        {
            let name = family(&m.lfMessageFont);
            if !name.is_empty() {
                return name;
            }
        }
        // If Windows cannot supply its metrics, use the stock GUI font.
        let mut lf: LOGFONTW = zeroed();
        GetObjectW(
            GetStockObject(DEFAULT_GUI_FONT),
            size_of::<LOGFONTW>() as i32,
            (&mut lf as *mut LOGFONTW).cast(),
        );
        family(&lf)
    }
}
impl Families {
    fn load() -> Self {
        unsafe {
            unsafe extern "system" fn collect(
                font: *const LOGFONTW,
                _: *const TEXTMETRICW,
                _: u32,
                ctx: LPARAM,
            ) -> i32 {
                let list = &mut *(ctx as *mut Vec<String>);
                let name = family(&*font);
                if !name.is_empty() && !name.starts_with('@') {
                    list.push(name)
                }
                1
            }
            let mut list: Vec<String> = vec![];
            let display = space_platform::gdi::WindowDc::get(0);
            let dc = display.raw();
            if dc != 0 {
                let mut spec: LOGFONTW = zeroed();
                spec.lfCharSet = DEFAULT_CHARSET;
                EnumFontFamiliesExW(dc, &spec, Some(collect), &mut list as *mut _ as isize, 0);
            }
            list.sort();
            list.dedup();

            Self {
                installed: list,
                system: system_face(),
            }
        }
    }
    fn find(&self, requested: &str) -> Option<&str> {
        let search = |name: &str| {
            self.installed
                .binary_search_by(|s| s.as_str().cmp(name))
                .ok()
                .map(|i| self.installed[i].as_str())
        };
        search(requested).or_else(|| match requested {
            "文渊黑体" => search("WenYuan Sans SC"),
            "WenYuan Sans SC" => search("文渊黑体"),
            _ => self
                .installed
                .iter()
                .find(|s| s.eq_ignore_ascii_case(requested))
                .map(String::as_str),
        })
    }
    fn resolve(&self, requested: &str) -> &str {
        self.find(requested).unwrap_or(&self.system)
    }
}
// Label fonts are frequently reused across pages. Keep references alive while
// selected and cap the set even when stepping through every installed font.
thread_local! {
    static LABELS: std::cell::RefCell<Vec<(String, i32, i32, std::rc::Rc<Object>)>> = const { std::cell::RefCell::new(Vec::new()) };
}
pub(super) fn for_label(face: &str, pixels: i32, weight: i32) -> std::rc::Rc<Object> {
    LABELS.with(|slot| {
        let mut items = slot.borrow_mut();
        if let Some(found) = items
            .iter()
            .find(|(f, p, w, _)| f == face && *p == pixels && *w == weight)
        {
            return found.3.clone();
        }
        let font = std::rc::Rc::new(create(face, pixels, weight));
        if items.len() >= 64 {
            items.clear();
        }
        if font.raw() != 0 {
            items.push((face.to_owned(), pixels, weight, font.clone()));
        }
        font
    })
}
pub(super) fn refresh() {
    LABELS.with(|v| v.borrow_mut().clear());
    CACHE.with(|v| {
        v.take();
    });
}
fn with<T>(f: impl FnOnce(&Families) -> T) -> T {
    CACHE.with(|v| f(v.borrow_mut().get_or_insert_with(Families::load)))
}
pub(super) fn names() -> Vec<String> {
    with(|v| {
        let mut top = Vec::new();
        for name in [
            "文渊黑体",
            "Segoe UI",
            &v.system,
            "Microsoft YaHei UI",
            "微软雅黑",
            "等线",
            "思源黑体",
            "霞鹜文楷",
            "宋体",
            "楷体",
            "Consolas",
        ] {
            if let Some(found) = v.find(name) {
                if !top.iter().any(|n| n == found) {
                    top.push(found.to_owned())
                }
            }
        }
        let mut others = v.installed.clone();
        others.retain(|s| !top.contains(s));
        top.extend(others);
        top
    })
}
pub(super) fn resolved_name(requested: &str) -> String {
    with(|v| v.resolve(requested).to_owned())
}
pub(super) fn display_name(requested: &str) -> String {
    with(|v| v.find(requested).unwrap_or("系统默认").to_owned())
}
pub(crate) fn create(requested: &str, pixels: i32, weight: i32) -> Object {
    let face = with(|v| wide(v.resolve(requested)));
    unsafe {
        Object::from_raw(CreateFontW(
            -pixels,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        ))
    }
}
#[cfg(test)]
pub(crate) unsafe fn verify(dc: HDC) {
    let actual = |request: &str| {
        let font = create(request, 32, 400);
        let _sel = Selection::select(dc, font.raw());
        let mut name = [0u16; 64];
        let n = GetTextFaceW(dc, name.len() as i32, name.as_mut_ptr());
        assert!(n > 0);
        String::from_utf16_lossy(&name[..n as usize])
            .trim_end_matches(char::from(0))
            .to_string()
    };
    let system = system_face();
    assert!(!system.is_empty());
    for name in ["SpaceTome_missing_body", "SpaceTome_missing_digits", ""] {
        assert_eq!(actual(name), system);
    }
    for name in ["文渊黑体", "Segoe UI"] {
        assert_eq!(actual(name), with(|v| v.resolve(name).to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_faces_track_the_current_windows_setting() {
        let mut f = Families {
            installed: vec!["Custom".into(), "WenYuan Sans SC".into()],
            system: "System face".into(),
        };
        assert_eq!(f.resolve("文渊黑体"), "WenYuan Sans SC");
        assert_eq!(f.resolve("custom"), "Custom");
        assert_eq!(f.resolve("Missing"), "System face");
        f.system = "Another system face".into();
        assert_eq!(f.resolve("Missing"), "Another system face");
        assert_eq!(f.resolve("Segoe UI"), "Another system face");
        assert_eq!(f.resolve("Custom"), "Custom");
    }
}
