//! Immutable checkpoints. Acknowledgement follows SQLite commit. If the receiver
//! or the sender exits mid-delivery, reuse exactly the bytes staged on disk.
use anyhow::{ensure, Result};
use space_core::stats::{Batch, LIMIT};
use std::{
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

fn filename(batch: &Batch) -> Result<String> {
    ensure!(
        batch.session.len() == 32
            && batch.session.bytes().all(|c| c.is_ascii_hexdigit())
            && batch.sequence > 0,
        "批次标识无效"
    );
    Ok(format!("{}-{:016}.json", batch.session, batch.sequence))
}
fn directory(profile: &Path) -> Result<PathBuf> {
    let mut path = profile.to_owned();
    for name in ["Data", "SpaceInput", "Pending"] {
        path.push(name);
        // An idle checkpoint still retries previously unacknowledged files.
        // Avoid a failing directory creation at every level on every poll.
        let info = match fs::symlink_metadata(&path) {
            Ok(existing) => existing,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                match fs::create_dir(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.into()),
                }
                fs::symlink_metadata(&path)?
            }
            Err(e) => return Err(e.into()),
        };
        ensure!(
            info.is_dir() && info.file_attributes() & 0x400 == 0,
            "批次目录不可用"
        );
    }
    Ok(path)
}
// The keyboard and clipboard producers may checkpoint at the same time.
// Never open a partially written .pending file. No lock spans pipe I/O.
static WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn stage(profile: &Path, batches: &[Batch]) -> Result<()> {
    if batches.is_empty() {
        return Ok(());
    }
    let _writing = WRITES.lock().unwrap_or_else(|e| e.into_inner());
    let dir = directory(profile)?;
    for batch in batches {
        let name = filename(batch)?;
        let body = serde_json::to_vec(batch)?;
        ensure!(body.len() <= LIMIT, "批次过大");
        let file = dir.join(&name);
        if file.try_exists()? {
            crate::check_file(&file)?;
            ensure!(fs::read(&file)? == body, "批次内容冲突");
            continue;
        }
        let tmp = dir.join(format!("{name}.pending"));
        if tmp.try_exists()? {
            crate::check_file(&tmp)?;
            let prior = fs::read(&tmp)?;
            // Retry a short write only if every persisted byte is a prefix
            // of this still-owned immutable in-memory batch.
            ensure!(body.starts_with(&prior), "暂存记录冲突");
            let mut f = fs::OpenOptions::new().append(true).open(&tmp)?;
            f.write_all(&body[prior.len()..])?;
            f.sync_all()?;
        } else {
            let mut f = fs::File::create_new(&tmp)?;
            f.write_all(&body)?;
            f.sync_all()?;
        }
        fs::rename(tmp, file)?;
    }
    Ok(())
}
fn load(file: &Path) -> Result<Vec<u8>> {
    crate::check_file(file)?;
    ensure!(fs::metadata(file)?.len() <= LIMIT as u64, "批次大小无效");
    let raw = fs::read(file)?;
    let batch: Batch = serde_json::from_slice(&raw)?;
    let expected = filename(&batch)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    ensure!(
        name.strip_suffix(".pending").unwrap_or(&name) == expected,
        "批次文件名不符"
    );
    Ok(raw)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrainStatus {
    Complete,
    Retained,
}

/// Skip individual damaged or unconfirmed files so later days can still drain.
/// Stop this pass on transport errors and retry from the original files later.
pub async fn drain_pending<F: std::future::Future<Output = Result<bool>>>(
    profile: &Path,
    mut confirm: impl FnMut(std::sync::Arc<Vec<u8>>) -> F,
) -> Result<DrainStatus> {
    let mut files = {
        // Take the directory snapshot between writes. Otherwise another
        // producer could rename a .pending file before we open it.
        let _reading = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        fs::read_dir(directory(profile)?)?
            .map(|r| r.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?
    };
    files.sort();
    let mut status = DrainStatus::Complete;
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !name.ends_with(".json") && !name.ends_with(".json.pending") {
            continue;
        }
        let loaded = {
            let _reading = WRITES.lock().unwrap_or_else(|e| e.into_inner());
            load(&path)
        };
        let Ok(bytes) = loaded else {
            status = DrainStatus::Retained;
            continue;
        };
        // The acknowledgement covers only the submitted bytes. Recheck after waiting.
        let body = std::sync::Arc::new(bytes);
        if !confirm(body.clone()).await? {
            status = DrainStatus::Retained;
            continue;
        }
        let _removing = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        if !load(&path).is_ok_and(|bytes| bytes == *body) {
            status = DrainStatus::Retained;
            continue;
        }
        fs::remove_file(path)?;
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    // These in-memory acknowledgements never yield. A pending future would
    // indicate a runtime dependency or unexpected work in the disk queue.
    fn run(future: impl std::future::Future<Output = Result<DrainStatus>>) -> Result<DrainStatus> {
        use std::task::{Context, Poll, Waker};
        match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("unexpected pending I/O"),
        }
    }

    fn drain(profile: &Path) -> Result<DrainStatus> {
        run(drain_pending(profile, async |_| {
            panic!("invalid records cannot be delivered")
        }))
    }

    #[test]
    fn acknowledgement_covers_only_the_original_bytes() -> Result<()> {
        let profile = crate::test_output::root().join(space_platform::random_id()?);
        fs::create_dir_all(&profile)?;
        let mut batch = Batch {
            session: space_platform::random_id()?,
            sequence: 1,
            day: "2026-12-14".into(),
            ..Batch::default()
        };
        stage(&profile, std::slice::from_ref(&batch))?;
        let path = directory(&profile)?.join(filename(&batch)?);
        let original = fs::read(&path)?;
        assert_eq!(
            run(drain_pending(&profile, async |_| Ok(false)))?,
            DrainStatus::Retained
        );
        assert_eq!(fs::read(&path)?, original);
        batch.injected = 1;
        let replaced = serde_json::to_vec(&batch)?;
        let changed = run(drain_pending(&profile, async |body| {
            assert_eq!(*body, original);
            fs::write(&path, &replaced)?;
            Ok(true)
        }))?;
        assert_eq!(changed, DrainStatus::Retained);
        assert_eq!(fs::read(&path)?, replaced);
        assert_eq!(
            run(drain_pending(&profile, async |body| Ok(*body == replaced)))?,
            DrainStatus::Complete
        );
        assert!(!path.try_exists()?);
        Ok(())
    }

    #[test]
    fn torn_checkpoint_is_retained_until_its_owner_retries() -> Result<()> {
        let profile = crate::test_output::root().join(space_platform::random_id()?);
        fs::create_dir_all(&profile)?;
        assert_eq!(drain(&profile)?, DrainStatus::Complete);

        let batch = Batch {
            session: space_platform::random_id()?,
            sequence: 1,
            day: "2026-09-14".into(),
            ..Batch::default()
        };
        let bytes = serde_json::to_vec(&batch)?;
        let file = directory(&profile)?.join(filename(&batch)?);
        let tmp = file.with_extension("json.pending");
        let prefix = &bytes[..bytes.len() / 2];
        fs::write(&tmp, prefix)?;
        assert_eq!(drain(&profile)?, DrainStatus::Retained);
        assert_eq!(fs::read(&tmp)?, prefix);

        stage(&profile, std::slice::from_ref(&batch))?;
        assert!(!tmp.try_exists()?);
        assert_eq!(load(&file)?, bytes);
        let conflicting = Batch {
            injected: 1,
            ..batch
        };
        assert!(stage(&profile, &[conflicting]).is_err());
        assert_eq!(load(&file)?, bytes);
        Ok(())
    }
}
