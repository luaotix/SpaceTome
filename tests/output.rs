//! Only compiled into test binaries. Direct cargo tests own a private
//! scratch directory for the lifetime of the worker thread.
use std::{fs, path::PathBuf};

fn base() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(".artifacts")
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let dir = base();
        fs::create_dir_all(&dir).unwrap();
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for n in 0..1000 {
            let p = dir.join(format!("rust-{}-{id}-{n}", std::process::id()));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => panic!("{e}"),
            }
        }
        panic!("no free test folder")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("test scratch still in use {:?}: {e}", self.0);
        }
    }
}

pub fn root() -> PathBuf {
    if let Ok(key) = std::env::var("SPACE_TEST_RUN") {
        assert!(key.len() == 12 && key.bytes().all(|b| b.is_ascii_hexdigit()));
        let dir = base().join("runs").join(key);
        assert!(dir.join("owner.json").is_file());
        let work = dir.join(".artifacts");
        assert!(work.is_dir());
        return work;
    }
    thread_local!(static DIR: Scratch = Scratch::new());
    DIR.with(|d| d.0.clone())
}
