//! Private stdin/stdout reuse for the fixed v2 executable. The child only sees
//! "process" and cannot return paths, commands, or raw input to the caller.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin},
    sync::{mpsc, Mutex},
};
const EXE: &str = "daily-wordcloud.exe";
struct Worker {
    program: PathBuf,
    child: Child,
    input: ChildStdin,
    replies: mpsc::Receiver<Vec<u8>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
impl Worker {
    fn spawn(dir: &Path, program: PathBuf) -> Result<Self> {
        let mut child = Command::new(&program)
            .current_dir(dir)
            .arg("worker")
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().context("worker input")?;
        let mut output = BufReader::new(child.stdout.take().context("worker output")?);
        let (tx, replies) = mpsc::sync_channel(1);
        std::thread::spawn(move || loop {
            let mut line = vec![];
            if output
                .by_ref()
                .take(4096)
                .read_until(b'\n', &mut line)
                .is_err()
                || line.last() != Some(&b'\n')
                || tx.send(line).is_err()
            {
                break;
            }
        });
        Ok(Self {
            program,
            child,
            input,
            replies,
        })
    }
}
pub(super) struct Receipt {
    pub id: String,
    pub revision: i64,
}
fn invoke(dir: &Path) -> Result<Receipt> {
    let exe = at(dir, &[EXE])?;
    space_storage::check_file(&exe)?;
    space_storage::check_file(&at(dir, &["e_sqlite3.dll"])?)?;
    let mut slot = WORKER.lock().map_err(|_| anyhow!("worker unavailable"))?;
    let mut worker = match slot.take() {
        Some(mut w) if w.program == exe => {
            if w.child.try_wait()?.is_none() {
                w
            } else {
                Worker::spawn(dir, exe.clone())?
            }
        }
        _ => Worker::spawn(dir, exe.clone())?,
    };
    // A 60-second idle shutdown can race the very next request. Only retry a
    // clean idle exit, never a failed, timed out or malformed response.
    for attempt in 0..2 {
        let sent = worker.input.write_all(b"process\n").is_ok();
        let response = if sent {
            worker.replies.recv_timeout(Duration::from_secs(90))
        } else {
            Err(mpsc::RecvTimeoutError::Disconnected)
        };
        match response {
            Ok(bytes) => {
                let reply: Value = serde_json::from_slice(&bytes)?;
                ensure!(
                    reply["protocol"] == 2 && reply["status"] == "ok",
                    "invalid response"
                );
                let receipt = Receipt {
                    id: reply["source_id"]
                        .as_str()
                        .context("missing source")?
                        .to_owned(),
                    revision: reply["revision"].as_i64().context("missing revision")?,
                };
                *slot = Some(worker);
                return Ok(receipt);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) if attempt == 0 => {
                for _ in 0..10 {
                    if worker.child.try_wait()?.is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
                ensure!(
                    worker.child.try_wait()?.is_some_and(|s| s.success()),
                    "worker failed"
                );
                worker = Worker::spawn(dir, exe.clone())?;
            }
            _ => bail!("worker timeout or unexpected exit"),
        }
    }
    bail!("worker offline")
}
pub(super) fn process(root: &Path, source: &Path) -> Result<Option<Receipt>> {
    let generation = pending_generation(source, true)?;
    let dir = at(root, &["extensions", "daily-wordcloud"])?;
    let manifest = at(&dir, &["extension.toml"])?;
    if generation.is_none() && !manifest.try_exists()? {
        return Ok(None);
    }
    space_storage::check_file(source)?;
    space_storage::check_file(&manifest)?;
    let spec: toml::Table = paths::text(&paths::read(&manifest, 64 * 1024)?)?.parse()?;
    let receipt = if spec.get("exe").and_then(toml::Value::as_str) == Some(EXE) {
        Some(invoke(&dir)?)
    } else {
        if generation.is_some() {
            python(&dir, &spec)?
        }
        None
    };
    if let Some(g) = generation {
        ensure!(
            pending_generation(source, false)?.is_none_or(|next| next > g),
            "本批分词尚未完成"
        );
    }
    Ok(receipt)
}
fn python(extension: &Path, spec: &toml::Table) -> Result<()> {
    let exe = at(extension, &["runtime", "python.exe"])?;
    let main = at(extension, &["main.py"])?;
    for file in [&exe, &main] {
        space_storage::check_file(file)?
    }
    ensure!(
        spec.get("exe").and_then(toml::Value::as_str) == Some("runtime/python.exe")
            && spec
                .get("args")
                .and_then(toml::Value::as_array)
                .and_then(|a| a.last())
                .and_then(toml::Value::as_str)
                == Some("main.py"),
        "每日词云扩展入口不匹配"
    );
    // Never use the shell, PATH, arguments from the manifest, or the offline viewer.
    let mut child = Command::new(exe)
        .current_dir(extension)
        .args(["-E", "-B", "-X", "utf8"])
        .arg(main)
        .arg("process")
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                ensure!(status.success(), "分词进程未完成");
                break;
            }
            Ok(None) if start.elapsed() < Duration::from_secs(90) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                bail!("等待分词进程失败");
            }
        }
    }
    Ok(())
}
