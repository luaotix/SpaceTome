//! UIAutomationClient.h. Only callable methods have function-pointer types.
//! Other named entries preserve the full binary layout and cannot be called.
use super::*;
use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

const AUTOMATION: GUID = GUID::from_u128(0xFF48DBA4_60EF_4201_AA87_54103EEF594E);
const CLIENT: GUID = GUID::from_u128(0x30CBE57D_D9D0_452A_AB13_7AC5AC4825EE);
const TEXT_PATTERN: GUID = GUID::from_u128(0x32EBA289_3583_42C9_9C59_3B6D9A1E9B6A);
const SELECTION_ITEM: GUID = GUID::from_u128(0xA8EFA66A_0FDA_421A_9194_38021F3578EA);

type Walk = unsafe extern "system" fn(Raw, Raw, Out) -> i32;
type Unused = *const c_void;

#[repr(C)]
pub struct Client {
    unknown: Unknown,
    same: unsafe extern "system" fn(Raw, Raw, Raw, *mut i32) -> i32,
    compare_runtime_ids: Unused,
    root: Unused,
    element_from_handle: unsafe extern "system" fn(Raw, isize, Out) -> i32,
    from_point: Unused,
    focused: GetObject,
    root_cached: Unused,
    handle_cached: Unused,
    point_cached: Unused,
    focus_cached: Unused,
    create_walker: Unused,
    control_walker: Unused,
    content_walker: Unused,
    raw_walker: GetObject,
    raw_condition: Unused,
    control_condition: Unused,
    content_condition: Unused,
    create_request: Unused,
    true_condition: Unused,
    false_condition: Unused,
    property_condition: Unused,
    property_condition_ex: Unused,
    and: Unused,
    and_array: Unused,
    and_native: Unused,
    or: Unused,
    or_array: Unused,
    or_native: Unused,
    negate: Unused,
    add_automation: Unused,
    remove_automation: Unused,
    add_property_native: Unused,
    add_property: Unused,
    remove_property: Unused,
    add_structure: Unused,
    remove_structure: Unused,
    add_focus: Unused,
    remove_focus: Unused,
    remove_all: Unused,
    int_to_safe: Unused,
    int_to_native: Unused,
    rect_to_variant: Unused,
    variant_to_rect: Unused,
    rects_to_native: Unused,
    proxy_entry: Unused,
    proxy_mapping: Unused,
    property_name: Unused,
    pattern_name: Unused,
    supported_patterns: Unused,
    supported_properties: Unused,
    check_not_supported: Unused,
    reserved_not_supported: Unused,
    reserved_mixed: Unused,
    from_accessible: Unused,
    accessible_cached: Unused,
}

#[repr(C)]
pub struct Walker {
    unknown: Unknown,
    parent: Walk,
    first: Walk,
    last: Unused,
    next: Walk,
    previous: Unused,
    normalize: Unused,
    parent_cached: Unused,
    first_cached: Unused,
    last_cached: Unused,
    next_cached: Unused,
    previous_cached: Unused,
    normalize_cached: Unused,
    condition: Unused,
}

#[repr(C)]
pub struct Element {
    unknown: Unknown,
    set_focus: Unused,
    runtime_id: Unused,
    find_first: Unused,
    find_all: Unused,
    find_first_cached: Unused,
    find_all_cached: Unused,
    update_cache: Unused,
    current_property: Unused,
    current_property_ex: Unused,
    cached_property: Unused,
    cached_property_ex: Unused,
    pattern: unsafe extern "system" fn(Raw, i32, *const GUID, Out) -> i32,
    cached_pattern_as: Unused,
    current_pattern: Unused,
    cached_pattern: Unused,
    cached_parent: Unused,
    cached_children: Unused,
    process_id: Unused,
    kind: GetInt,
    localized_type: Unused,
    name: unsafe extern "system" fn(Raw, *mut BSTR) -> i32,
    accelerator: Unused,
    access_key: Unused,
    focused: Unused,
    focusable: Unused,
    enabled: Unused,
    automation_id: Unused,
    class: Unused,
    help: Unused,
    culture: Unused,
    control: Unused,
    content: Unused,
    protected: GetInt,
    native_window: Unused,
    item_type: Unused,
    offscreen: Unused,
    orientation: Unused,
    framework: Unused,
    required: Unused,
    item_status: Unused,
    bounds: Unused,
    label: Unused,
    aria_role: Unused,
    aria_properties: Unused,
    valid: Unused,
    controls: Unused,
    described_by: Unused,
    flows_to: Unused,
    provider: Unused,
    cached_process_id: Unused,
    cached_kind: Unused,
    cached_localized_type: Unused,
    cached_name: Unused,
    cached_accelerator: Unused,
    cached_access_key: Unused,
    cached_focused: Unused,
    cached_focusable: Unused,
    cached_enabled: Unused,
    cached_automation_id: Unused,
    cached_class: Unused,
    cached_help: Unused,
    cached_culture: Unused,
    cached_control: Unused,
    cached_content: Unused,
    cached_protected: Unused,
    cached_native_window: Unused,
    cached_item_type: Unused,
    cached_offscreen: Unused,
    cached_orientation: Unused,
    cached_framework: Unused,
    cached_required: Unused,
    cached_item_status: Unused,
    cached_bounds: Unused,
    cached_label: Unused,
    cached_aria_role: Unused,
    cached_aria_properties: Unused,
    cached_valid: Unused,
    cached_controls: Unused,
    cached_described_by: Unused,
    cached_flows_to: Unused,
    cached_provider: Unused,
    clickable_point: Unused,
}

#[repr(C)]
struct SelectionItem {
    unknown: Unknown,
    select: unsafe extern "system" fn(Raw) -> i32,
    add_to_selection: Unused,
    remove_from_selection: Unused,
    selected: GetInt,
}

#[repr(C)]
pub struct Pattern {
    unknown: Unknown,
    range_from_point: Unused,
    range_from_child: Unused,
    selection: GetObject,
    visible_ranges: Unused,
    document_range: Unused,
    supported_selection: Unused,
}

#[repr(C)]
pub struct Ranges {
    unknown: Unknown,
    count: GetInt,
    at: unsafe extern "system" fn(Raw, i32, Out) -> i32,
}

#[repr(C)]
pub struct Range {
    unknown: Unknown,
    clone: Unused,
    compare: Unused,
    distance: unsafe extern "system" fn(Raw, i32, Raw, i32, *mut i32) -> i32,
    expand: Unused,
    find_attribute: Unused,
    find_text: Unused,
    attribute: Unused,
    rectangles: Unused,
    enclosing_element: Unused,
    text: unsafe extern "system" fn(Raw, i32, *mut BSTR) -> i32,
    move_by: Unused,
    move_endpoint: Unused,
    move_endpoint_to: Unused,
    select: Unused,
    add_selection: Unused,
    remove_selection: Unused,
    scroll_into_view: Unused,
    children: Unused,
}

impl Com<Client> {
    pub fn new() -> Result<Self> {
        unsafe {
            Self::take(|out| {
                CoCreateInstance(&AUTOMATION, null_mut(), CLSCTX_INPROC_SERVER, &CLIENT, out)
            })
        }
    }
    pub fn element_from_handle(&self, hwnd: isize) -> Result<Com<Element>> {
        unsafe { Com::take(|out| (self.table().element_from_handle)(self.raw(), hwnd, out)) }
    }
    pub fn focus(&self) -> Result<Com<Element>> {
        unsafe { Com::take(|out| (self.table().focused)(self.raw(), out)) }
    }
    pub fn same(&self, a: &Com<Element>, b: &Com<Element>) -> Result<bool> {
        let mut same = 0;
        require(unsafe { (self.table().same)(self.raw(), a.raw(), b.raw(), &mut same) } == 0)?;
        Ok(same != 0)
    }
    pub fn walker(&self) -> Result<Com<Walker>> {
        unsafe { Com::take(|out| (self.table().raw_walker)(self.raw(), out)) }
    }
}

impl Com<Element> {
    pub fn name(&self) -> Result<String> {
        bstr(|out| unsafe { (self.table().name)(self.raw(), out) })
    }
    pub fn ensure_selected(&self) -> Result<()> {
        unsafe {
            let item = Com::<SelectionItem>::take(|out| {
                (self.table().pattern)(self.raw(), 10010, &SELECTION_ITEM, out)
            })?;
            if item.int(item.table().selected)? == 0 {
                require((item.table().select)(item.raw()) >= 0)?;
                require(item.int(item.table().selected)? != 0)?;
            }
            Ok(())
        }
    }
    pub fn kind(&self) -> Result<i32> {
        unsafe { self.int(self.table().kind) }
    }
    pub fn text_pattern(&self) -> Result<Option<Com<Pattern>>> {
        unsafe {
            require(self.int(self.table().protected)? == 0)?;
            Com::optional(|out| {
                let result = (self.table().pattern)(self.raw(), 10014, &TEXT_PATTERN, out);
                // E_NOINTERFACE or UIA_E_NOTSUPPORTED can be transient while the
                // browser is still building its accessibility tree.
                if matches!(result as u32, 0x80004002 | 0x80040204) {
                    0
                } else {
                    result
                }
            })
        }
    }
}

impl Com<Walker> {
    fn follow(&self, element: &Com<Element>, method: Walk) -> Result<Option<Com<Element>>> {
        unsafe { Com::optional(|out| method(self.raw(), element.raw(), out)) }
    }
    pub fn parent(&self, element: &Com<Element>) -> Result<Option<Com<Element>>> {
        self.follow(element, self.table().parent)
    }
    pub fn first(&self, element: &Com<Element>) -> Result<Option<Com<Element>>> {
        self.follow(element, self.table().first)
    }
    pub fn next(&self, element: &Com<Element>) -> Result<Option<Com<Element>>> {
        self.follow(element, self.table().next)
    }
}

impl Com<Pattern> {
    pub fn read_range(&self) -> Result<Option<Com<Range>>> {
        unsafe {
            let ranges: Option<Com<Ranges>> =
                Com::optional(|out| (self.table().selection)(self.raw(), out))?;
            let Some(ranges) = ranges else {
                return Ok(None);
            };
            match ranges.int(ranges.table().count)? {
                0 => Ok(None),
                1 => Com::optional(|out| (ranges.table().at)(ranges.raw(), 0, out)),
                _ => Err(Unavailable),
            }
        }
    }
}
impl Com<Range> {
    pub fn compare(&self, from: i32, other: &Self, to: i32) -> Result<i32> {
        let mut distance = 0;
        require(
            unsafe { (self.table().distance)(self.raw(), from, other.raw(), to, &mut distance) }
                == 0,
        )?;
        Ok(distance)
    }
    pub fn text(&self) -> Result<String> {
        bstr(|out| unsafe { (self.table().text)(self.raw(), -1, out) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn uia_interfaces_match_sdk() {
        let p = size_of::<Raw>();
        assert_eq!(size_of::<Client>(), 58 * p);
        assert_eq!(offset_of!(Client, same), 3 * p);
        assert_eq!(offset_of!(Client, element_from_handle), 6 * p);
        assert_eq!(offset_of!(Client, focused), 8 * p);
        assert_eq!(offset_of!(Client, raw_walker), 16 * p);
        assert_eq!(size_of::<Walker>(), 16 * p);
        assert_eq!(offset_of!(Walker, parent), 3 * p);
        assert_eq!(offset_of!(Walker, first), 4 * p);
        assert_eq!(offset_of!(Walker, next), 6 * p);
        assert_eq!(size_of::<Element>(), 85 * p);
        assert_eq!(offset_of!(Element, pattern), 14 * p);
        assert_eq!(offset_of!(Element, kind), 21 * p);
        assert_eq!(offset_of!(Element, name), 23 * p);
        assert_eq!(offset_of!(SelectionItem, select), 3 * p);
        assert_eq!(offset_of!(SelectionItem, selected), 6 * p);
        assert_eq!(offset_of!(Element, protected), 35 * p);
        assert_eq!(size_of::<Pattern>(), 9 * p);
        assert_eq!(offset_of!(Pattern, selection), 5 * p);
        assert_eq!(size_of::<Ranges>(), 5 * p);
        assert_eq!(offset_of!(Ranges, at), 4 * p);
        assert_eq!(size_of::<Range>(), 21 * p);
        assert_eq!(offset_of!(Range, distance), 5 * p);
        assert_eq!(offset_of!(Range, text), 12 * p);
    }
}
