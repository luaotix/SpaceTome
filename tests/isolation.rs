use space_core::engine::{Action, Engine, Modes};
use space_storage::prepare;
use std::{fs, path::PathBuf};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

fn fixture() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = crate::test_output::root().join(format!(
        "isolated-{}-{}-{}",
        NEXT.fetch_add(1, Ordering::Relaxed),
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    root
}
#[test]
fn foreign_profiles_remain_untouched() {
    let root = fixture();
    let data = root.join("Data");
    fs::create_dir(&data).unwrap();
    assert!(prepare(&data).is_err());
    assert!(!data.join("Trial").exists());
    let trial = root.join("Trial");
    fs::create_dir(&trial).unwrap();
    fs::write(trial.join("existing.md"), b"private fixture").unwrap();
    assert!(prepare(&root).is_err());
    assert!(!trial.join(".spacetome-trial-v1").exists());
    assert_eq!(
        fs::read(trial.join("existing.md")).unwrap(),
        b"private fixture"
    );
}

#[test]
fn trial_identity_and_repeat_start() {
    let root = fixture();
    let trial = prepare(&root).unwrap();
    assert_eq!(trial, root.join("Trial"));
    assert_eq!(fs::read_dir(&trial).unwrap().count(), 1);
    assert_eq!(prepare(&root).unwrap(), trial);
    fs::write(trial.join(".spacetome-trial-v1"), b"unrelated").unwrap();
    assert!(prepare(&root).is_err());
}

#[test]
fn alias_to_outside_data_never_accepted() {
    let root = fixture();
    let trial = prepare(&root).unwrap();
    fs::write(root.join("reference.md"), "sample").unwrap();
    if let Err(e) = fs::hard_link(root.join("reference.md"), trial.join("target.md")) {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            eprintln!("Cannot create fixture link, {e}");
            return;
        }
        panic!("{e}");
    }
    assert!(prepare(&root).is_err());
    assert_eq!(fs::read(root.join("reference.md")).unwrap(), b"sample");
}

#[test]
fn lost_modifier_recovery_requires_a_stable_witness() {
    let mut engine = Engine::for_split(Modes {
        split: true,
        word: false,
        third: true,
    });
    for key in [0x10, 0x11, 0x12, VK_LCONTROL, VK_LWIN, VK_RSHIFT, VK_RMENU] {
        engine.edge(key, true);
    }
    engine.recover_modifiers(VK_H, |_| false);
    assert!(engine.win() && engine.other_mods());
    engine.recover_modifiers(VK_LMENU, |vk| vk == VK_LMENU);
    assert!(engine.win() && engine.other_mods());
    engine.recover_modifiers(VK_H, |vk| vk == VK_H || vk == VK_RSHIFT);
    assert!(!engine.win() && engine.down(VK_RSHIFT));
    engine.edge(VK_F13, true);
    assert_eq!(engine.edge(VK_F13, false), Action::Chord("Space"));
    engine.recover_modifiers(VK_H, |vk| vk == VK_H);
    assert!(!engine.other_mods());
    engine.edge(VK_F13, true);
    assert_eq!(engine.edge(VK_F13, false), Action::Candidate);
}

#[cfg(test)]
#[path = "output.rs"]
mod test_output;
