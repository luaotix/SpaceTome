use super::*;

#[test]
fn registrations_end_with_the_idle_probe() {
    for enabled in [false, true] {
        for device in [Device::Keyboard, Device::Mouse] {
            let raw = device.registration(42, enabled);
            assert_eq!(raw.dwFlags & RIDEV_DEVNOTIFY, 0);
            assert_eq!(raw.dwFlags & RIDEV_INPUTSINK != 0, enabled);
            assert_eq!(raw.dwFlags & RIDEV_REMOVE != 0, !enabled);
            assert_eq!(raw.hwndTarget, if enabled { 42 } else { 0 });
        }
    }
}

#[test]
fn only_raw_keyboard_and_pointer_headers_provide_evidence() {
    let mut header: RAWINPUTHEADER = unsafe { std::mem::zeroed() };
    header.dwType = RIM_TYPEMOUSE;
    assert_eq!(source(&header), Device::Mouse as u8);
    header.dwType = RIM_TYPEKEYBOARD;
    assert_eq!(source(&header), Device::Keyboard as u8);
    header.dwType = RIM_TYPEHID;
    assert_eq!(source(&header), 0);
}

#[test]
fn idle_and_slow_callbacks_do_not_trigger_repairs() {
    let mut w = Watch::new(0);
    assert!(!w.due(90_000, false, false));
    assert!(!w.due(90_750, false, true));
    assert!(!w.due(90_751, false, true));
    assert!(!w.due(91_500, true, false));
    assert!(!w.due(92_250, false, true));
    assert!(!w.due(93_000, false, true));
    assert!(!w.due(93_750, true, true));
    assert!(!w.due(180_000, false, false));
}

#[test]
fn a_lost_hook_gets_fast_retries_and_bounded_backoff() {
    let mut w = Watch::new(0);
    assert!(!w.due(2_250, false, true));
    assert!(!w.due(4_999, false, false));
    assert!(w.due(5_250, false, false));
    for now in [5_250, 6_000, 6_750] {
        assert!(w.due(now, false, false));
        w.result(now, false);
        assert!(!w.due(now + 749, false, true));
    }
    assert!(!w.due(36_749, false, false));
    assert!(w.due(36_750, false, false));
    w.result(36_750, true);
    assert!(!w.due(43_000, false, true));
    assert!(!w.due(67_000, false, false));
    assert!(!w.due(68_000, false, true));
    assert!(w.due(68_750, false, false));
    w.result(68_750, true);
    assert!(!w.due(69_000, true, false));
    assert!(!w.due(72_000, false, true));
    assert!(w.due(74_000, false, true));
}

#[test]
fn isolated_keyboard_header_cannot_trigger_a_reset() {
    let mut w = Watch::new(0);
    let key = Device::Keyboard as u8;
    let mouse = Device::Mouse as u8;
    let once = merge_activity(merge_activity(0, key), mouse);
    assert_eq!(merge_activity(once, mouse), once);
    assert!(!w.evidence(Device::Keyboard, 6_000, once));
    assert!(w.evidence(Device::Mouse, 6_000, once));
    assert!(!w.due(6_750, false, false));
    assert!(!w.evidence(Device::Keyboard, 16_000, key));
    assert!(!w.due(16_750, true, false));
    assert!(!w.evidence(Device::Keyboard, 22_000, key));
    assert!(w.evidence(Device::Keyboard, 22_750, key));
    assert!(!w.due(22_750, false, true));
    assert!(!w.due(23_500, true, false));
    assert!(!w.due(32_000, false, false));
    let twice = merge_activity(once, key);
    assert_eq!(merge_activity(twice, key), twice);
    assert!(w.evidence(Device::Keyboard, 32_750, twice));
    assert!(!w.due(32_750, false, true));
    assert!(w.due(33_500, false, false));
}

#[test]
fn callbacks_are_independent_and_multiple_pulses_coalesce() {
    CALLBACKS.set(0);
    Device::Mouse.pulse();
    Device::Mouse.pulse();
    assert_eq!(CALLBACKS.replace(0), Device::Mouse as u8);
    Device::Keyboard.pulse();
    assert_eq!(CALLBACKS.replace(0), Device::Keyboard as u8);
    assert_eq!(CALLBACKS.get(), 0);
}
