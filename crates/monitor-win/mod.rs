//! Taskbar layout and hardware providers for SpaceMonitor only.
pub mod appearance;
pub mod buttons;
pub mod hardware;
pub mod process_network;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub mod xaml;
