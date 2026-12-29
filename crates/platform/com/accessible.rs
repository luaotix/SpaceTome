//! MSAA (oleacc.h), IServiceProvider and IAccessible2 (Accessible2.idl,
//! AccessibleText.idl). Unused methods are opaque and never invoked.
use super::*;
use windows_sys::Win32::{
    Foundation::HWND,
    System::Variant::{VariantClear, VT_DISPATCH, VT_I4, VT_UNKNOWN},
    UI::Accessibility::AccessibleObjectFromWindow,
};

const ACCESSIBLE: GUID = GUID::from_u128(0x618736E0_3C3D_11CF_810C_00AA00389B71);
const SERVICE: GUID = GUID::from_u128(0x6D5140C1_7436_11CE_8034_00AA006009FA);
const ACCESSIBLE2: GUID = GUID::from_u128(0xE89F726E_C4F4_4C19_BB19_B647D7FA8478);
const TEXT: GUID = GUID::from_u128(0x24FD2FFB_3AAD_4A08_8335_A3AD89C0FB4B);

struct Variant(VARIANT);
impl Drop for Variant {
    fn drop(&mut self) {
        unsafe {
            VariantClear(&mut self.0);
        }
    }
}
impl Variant {
    fn empty() -> Self {
        Self(unsafe { std::mem::zeroed() })
    }
    fn index(i: i32) -> VARIANT {
        let mut value: VARIANT = unsafe { std::mem::zeroed() };
        value.Anonymous.Anonymous.vt = VT_I4;
        value.Anonymous.Anonymous.Anonymous.lVal = i;
        value
    }
    fn int(&self) -> Result<i32> {
        unsafe {
            let v = &self.0.Anonymous.Anonymous;
            require(v.vt == VT_I4)?;
            Ok(v.Anonymous.lVal)
        }
    }
    fn child(&self) -> Result<Option<Com<Accessible>>> {
        unsafe {
            let v = &self.0.Anonymous.Anonymous;
            let raw = match v.vt {
                VT_DISPATCH => v.Anonymous.pdispVal,
                VT_UNKNOWN => v.Anonymous.punkVal,
                _ => return Ok(None),
            };
            if raw.is_null() {
                return Ok(None);
            }
            // QueryInterface acquires its own reference. VariantClear releases
            // only the IDispatch/IUnknown reference owned by this VARIANT.
            let table = &**raw.cast::<*const Unknown>();
            Com::optional(|out| (table.query)(raw, &ACCESSIBLE, out))
        }
    }
}

type Unused = *const c_void;
type Property = unsafe extern "system" fn(Raw, VARIANT, *mut VARIANT) -> i32;

#[repr(C)]
pub struct Accessible {
    dispatch: Dispatch,
    parent: Unused,
    count: GetInt,
    child: unsafe extern "system" fn(Raw, VARIANT, Out) -> i32,
    name: Unused,
    value: Unused,
    description: Unused,
    role: Property,
    state: Property,
    help: Unused,
    help_topic: Unused,
    shortcut: Unused,
    focus: unsafe extern "system" fn(Raw, *mut VARIANT) -> i32,
    selection: Unused,
    default_action: Unused,
    select: Unused,
    location: Unused,
    navigate: Unused,
    hit_test: Unused,
    do_action: Unused,
    set_name: Unused,
    set_value: Unused,
}
#[repr(C)]
struct Services {
    unknown: Unknown,
    query: unsafe extern "system" fn(Raw, *const GUID, *const GUID, Out) -> i32,
}
#[repr(C)]
pub struct Node {
    accessible: Accessible,
    relation_count: Unused,
    relation: Unused,
    relations: Unused,
    role: Unused,
    scroll_to: Unused,
    scroll_to_point: Unused,
    group_position: Unused,
    states: Unused,
    extended_role: Unused,
    localized_role: Unused,
    extended_state_count: Unused,
    extended_states: Unused,
    localized_states: Unused,
    id: GetInt,
    window: Unused,
    index: Unused,
    locale: Unused,
    attributes: Unused,
}
#[repr(C)]
pub struct Text {
    unknown: Unknown,
    add_selection: Unused,
    attributes: Unused,
    caret: GetInt,
    character_extents: Unused,
    count: GetInt,
    offset_at_point: Unused,
    range: unsafe extern "system" fn(Raw, i32, *mut i32, *mut i32) -> i32,
    text: unsafe extern "system" fn(Raw, i32, i32, *mut BSTR) -> i32,
    before: Unused,
    after: Unused,
    at: Unused,
    remove_selection: Unused,
    set_caret: Unused,
    set_selection: Unused,
    characters: Unused,
    scroll_substring: Unused,
    scroll_substring_to_point: Unused,
    new_text: Unused,
    old_text: Unused,
}

impl Com<Accessible> {
    pub fn role(&self) -> Result<i32> {
        self.number(self.table().role)
    }
    pub fn state(&self) -> Result<i32> {
        self.number(self.table().state)
    }
    pub fn child_count(&self) -> Result<i32> {
        unsafe { self.int(self.table().count) }
    }
    pub fn focused(hwnd: HWND) -> Result<Self> {
        let mut element = unsafe {
            Self::take(|out| AccessibleObjectFromWindow(hwnd, 0xFFFFFFFC, &ACCESSIBLE, out))?
        };
        for _ in 0..12 {
            let mut result = Variant::empty();
            require(unsafe { (element.table().focus)(element.raw(), &mut result.0) } >= 0)?;
            let Some(child) = result.child()? else { break };
            if child.raw() == element.raw() {
                break;
            }
            element = child;
        }
        Ok(element)
    }
    fn number(&self, property: Property) -> Result<i32> {
        let mut result = Variant::empty();
        require(unsafe { property(self.raw(), Variant::index(0), &mut result.0) } == 0)?;
        result.int()
    }
    pub fn child(&self, index: i32) -> Result<Option<Self>> {
        unsafe {
            if index < 0 || index >= self.int(self.table().count)? {
                return Ok(None);
            }
            let child: Option<Com<Unknown>> = Com::optional(|out| {
                (self.table().child)(self.raw(), Variant::index(index + 1), out)
            })?;
            child.map(|c| c.query(&ACCESSIBLE)).transpose()
        }
    }
    pub fn text(&self) -> Result<(Com<Node>, Com<Text>)> {
        unsafe {
            let provider: Com<Services> = self.query(&SERVICE)?;
            let node: Com<Node> = Com::take(|out| {
                (provider.table().query)(provider.raw(), &ACCESSIBLE, &ACCESSIBLE2, out)
            })?;
            let text = node.query(&TEXT)?;
            Ok((node, text))
        }
    }
}

impl Com<Node> {
    pub fn id(&self) -> Result<i32> {
        unsafe { self.int(self.table().id) }
    }
}
impl Com<Text> {
    pub fn count(&self) -> Result<i32> {
        unsafe { self.int(self.table().count) }
    }
    pub fn caret(&self) -> Result<i32> {
        unsafe { self.int(self.table().caret) }
    }
    pub fn selection(&self) -> Result<(i32, i32)> {
        let (mut start, mut end) = (0, 0);
        require(unsafe { (self.table().range)(self.raw(), 0, &mut start, &mut end) } == 0)?;
        Ok((start, end))
    }
    pub fn content(&self, start: i32, end: i32) -> Result<String> {
        bstr(|out| unsafe { (self.table().text)(self.raw(), start, end, out) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn msaa_and_ia2_abi() {
        let p = size_of::<Raw>();
        assert_eq!(size_of::<VARIANT>(), 8 + 2 * p);
        assert_eq!(align_of::<VARIANT>(), 8);
        assert_eq!(Variant(Variant::index(-42)).int().unwrap(), -42);
        assert!(Variant::empty().int().is_err());
        assert_eq!(offset_of!(Accessible, count), 8 * p);
        assert_eq!(offset_of!(Accessible, child), 9 * p);
        assert_eq!(offset_of!(Accessible, role), 13 * p);
        assert_eq!(offset_of!(Accessible, state), 14 * p);
        assert_eq!(offset_of!(Accessible, focus), 18 * p);
        assert_eq!(size_of::<Accessible>(), 28 * p);
        assert_eq!(offset_of!(Services, query), 3 * p);
        assert_eq!(offset_of!(Node, id), 41 * p);
        assert_eq!(size_of::<Node>(), 46 * p);
        assert_eq!(offset_of!(Text, caret), 5 * p);
        assert_eq!(offset_of!(Text, count), 7 * p);
        assert_eq!(offset_of!(Text, range), 9 * p);
        assert_eq!(offset_of!(Text, text), 10 * p);
        assert_eq!(size_of::<Text>(), 22 * p);
    }
}
