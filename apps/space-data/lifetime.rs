//! Observe both exit conditions without reserving a blocking worker.
use super::{Duration, Parent, Path, PathBuf, Result};
use crate::wait;

async fn observe(parent: &Parent, stop: &Path) -> std::io::Result<()> {
    let mut changes = wait::Directory::open(
        stop.parent().ok_or(std::io::ErrorKind::InvalidInput)?,
        false,
    )?;
    let exited = wait::exited(parent.0.as_ref());
    tokio::pin!(exited);
    // Arm first. A stop file created during a check leaves a pending wake.
    while !stop.exists() {
        tokio::select! {
            result = &mut exited => return result,
            result = changes.changed() => result?,
        }
    }
    Ok(())
}

pub(super) async fn stopped(parent: Parent, stop: PathBuf) -> Result<()> {
    while observe(&parent, &stop).await.is_err() {
        if parent.gone() || stop.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stop_file_before_and_after_arming_and_cancel() {
        let dir = std::env::temp_dir().join(space_platform::random_id().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("stop");
        let other = dir.join("other");
        let child = tokio::spawn(stopped(Parent(None), file.clone()));
        std::fs::write(&other, []).unwrap();
        tokio::time::sleep(Duration::from_millis(75)).await;
        assert!(!child.is_finished());
        std::fs::rename(&other, &file).unwrap();
        tokio::time::timeout(Duration::from_secs(2), child)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), stopped(Parent(None), file.clone()))
            .await
            .unwrap()
            .unwrap();
        std::fs::remove_file(&file).unwrap();
        let task = tokio::spawn(stopped(Parent(None), file.clone()));
        tokio::task::yield_now().await;
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        std::fs::remove_dir(&dir).unwrap();
    }
}
