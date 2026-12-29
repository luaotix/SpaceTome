//! Read only local PE files whose digest was verified by scripts/symbols.py.
use addr2line::Loader;
use serde_json::json;
use std::{env, error::Error};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let data = Loader::new(args.next().ok_or("missing debug image")?)?;
    let mut results = Vec::new();
    for arg in args {
        let rva: u32 = arg.to_str().ok_or("invalid offset")?.parse()?;
        let pc = data
            .relative_address_base()
            .checked_add(rva.into())
            .ok_or("address overflow")?;
        let mut frames = data.find_frames(pc)?;
        let mut locations = Vec::new();
        while let Some(frame) = frames.next()? {
            let name = frame.function.as_ref().map(|f| f.demangle()).transpose()?;
            let location = frame.location.as_ref();
            locations.push(json!({
                "function": name,
                "file": location.and_then(|l| l.file),
                "line": location.and_then(|l| l.line),
                "column": location.and_then(|l| l.column)
            }));
        }
        results.push(json!({"rva": rva, "frames": locations}));
    }
    println!("{}", json!(results));
    Ok(())
}
