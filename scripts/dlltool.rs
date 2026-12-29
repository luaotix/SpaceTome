//! Adapter for rustc's x64 raw-dylib imports. The official standalone GNU
//! toolchain ships LLD but lacks the GNU assembler needed by dlltool.
use std::{env, ffi::OsString, fs, process::Command};

fn main() {
    let args: Vec<_> = env::args_os().collect();
    let arg = |flag: &str| args[1+args.iter().position(|part| part == flag).unwrap()].clone();
    let input = arg("-d");
    let output = arg("-l");
    let name = arg("-D");
    assert_eq!(arg("-m"), "i386:x86-64");
    let text = fs::read_to_string(&input).unwrap();
    if !text.trim_start().to_ascii_uppercase().starts_with("LIBRARY") {
        fs::write(&input, format!("LIBRARY {}\n{}",name.to_string_lossy(),text)).unwrap();
    }
    let mut def = OsString::from("/def:");
    def.push(input);
    let mut lib = OsString::from("/out:");
    lib.push(output);
    let status = Command::new("rust-lld.exe")
        .args(["-flavor","link","/lib","/machine:x64"])
        .arg(def).arg(lib).status().unwrap();
    std::process::exit(status.code().unwrap_or(1));
}
