pub(super) const fn w<const N: usize>(a: &[u8; N]) -> [u16; N] {
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        out[i] = a[i] as u16;
        i += 1;
    }
    out
}

pub(super) const LINK: &[u16] = &w(b"SpaceMonitor.Glass.Link01\0");
pub(super) const CONTROL: &[u16] = &w(b"SpaceMonitor.Glass.Control01\0");
pub(super) const REVISION: &[u16] = &w(b"Glass.Revision\0");
pub(super) fn revision() -> isize {
    isize::from_str_radix(option_env!("SPACE_LAYOUT_REV").unwrap_or("0"), 16).unwrap_or(0)
}
pub(super) const START: u32 = 0x8000 + 81;
#[allow(dead_code)]
pub(super) const CHECK_MS: u32 = 350;
pub(super) const LEASE: u32 = 1800;
pub(super) const BEAT: &[u16] = &w(b"Glass.Beat\0");
pub(super) const MODE: &[u16] = &w(b"Glass.Mode\0");
pub(super) const APPLIED: &[u16] = &w(b"Glass.Applied\0");
pub(super) const PING: &[u16] = &w(b"Glass.Ping\0");
