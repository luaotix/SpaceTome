pub(super) const fn w<const N: usize>(a: &[u8; N]) -> [u16; N] {
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        out[i] = a[i] as u16;
        i += 1;
    }
    out
}

pub(super) const CLSID: u128 = 0x4123d286_7a95_4238_9202_aaea61f235a9;
pub(super) const LINK: &[u16] = &w(b"SpaceMonitor.Layout2\0");
pub(super) const REVISION: &[u16] = &w(b"SP.LayoutRevision\0");
pub(super) fn revision() -> isize {
    isize::from_str_radix(option_env!("SPACE_LAYOUT_REV").unwrap_or("0"), 16).unwrap_or(0)
}
pub(super) const CONTROL: &[u16] = &w(b"SpaceMonitor.Control2\0");
pub(super) const START: u32 = 0x8000 + 66;
pub(super) const BEAT: &[u16] = &w(b"SP.Beat\0");
pub(super) const GAP: &[u16] = &w(b"SP.Gap\0");
pub(super) const APPLIED: &[u16] = &w(b"SP.Applied\0");
pub(super) const PING: &[u16] = &w(b"SP.Ping\0");
pub(super) const MAX: i32 = 360;
pub(super) const LEASE: u32 = 1800;
pub(super) const CHECK_MS: u32 = 500;
const _: () = assert!(CHECK_MS < LEASE / 2);
pub(super) const LOOKING: isize = -2;

// Reserved negative replies. Positive values remain applied physical pixels.
pub(super) const MARGIN_CHANGED: isize = -3;
pub(super) const MARGIN_REFUSED: isize = -4;
