//! Tokio adapter for the authenticated local pipes. All wire values live
//! in space-protocol. Synchronous applications never link this adapter.
use anyhow::{ensure, Context, Result};
use space_platform::pipe::{verified_server_pid, with_user_security};
use space_protocol::{decode_length, encode_length, FLUSH_REQUEST, RECORDING_PROBE};
pub use space_protocol::{Ack, Pipe, ReadoutClick};
use space_storage::install::Module;
use std::{os::windows::io::AsHandle, path::Path, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
    time::timeout,
};
use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;

pub fn server(profile: &Path, kind: Pipe, first: bool) -> Result<NamedPipeServer> {
    // SAFETY: the descriptor and its backing allocation outlive this call.
    Ok(with_user_security(|attributes| unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(kind.name(profile), attributes)
    })?)
}

/// One consumer per endpoint. Only create a secondary instance while the
/// previous server handle still proves ownership of the pipe name.
pub struct Listener<'a> {
    profile: &'a Path,
    kind: Pipe,
    next: Option<NamedPipeServer>,
}
impl<'a> Listener<'a> {
    pub fn new(profile: &'a Path, kind: Pipe) -> Self {
        Self {
            profile,
            kind,
            next: server(profile, kind, true).ok(),
        }
    }
    /// Preserve an exclusive startup check while allowing subsequent
    /// connections to recover through the same bounded retry loop.
    pub fn started(profile: &'a Path, kind: Pipe, first: NamedPipeServer) -> Self {
        Self {
            profile,
            kind,
            next: Some(first),
        }
    }
    /// Keep the returned instance alive only while handling that client.
    /// A cancelled accept leaves the server owned by the listener.
    pub async fn accept(&mut self) -> NamedPipeServer {
        let mut delay = Duration::from_millis(50);
        loop {
            if let Some(pipe) = self.next.as_ref() {
                let connected = pipe.connect().await.is_ok();
                let replacement = server(self.profile, self.kind, false).ok();
                let old = std::mem::replace(&mut self.next, replacement);
                if let Some(client) = old.filter(|_| connected) {
                    return client;
                }
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(Duration::from_secs(2));
            if self.next.is_none() {
                self.next = server(self.profile, self.kind, true).ok();
            }
        }
    }
}

#[test]
fn listener_recovers_after_temporary_name_contention() {
    let root = std::env::temp_dir().join(space_platform::random_id().unwrap());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let kind = Pipe::Flush;
        let blocker = server(&root, kind, true).unwrap();
        let mut listener = Listener::new(&root, kind);
        assert!(listener.next.is_none());
        drop(blocker);
        for _ in 0..2 {
            let client = async {
                loop {
                    if let Ok(mut p) = ClientOptions::new().open(kind.name(&root)) {
                        p.write_u8(FLUSH_REQUEST).await.unwrap();
                        assert_eq!(read_ack(&mut p).await.unwrap(), Ack::Unconfirmed);
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            let serve = async {
                let mut pipe = listener.accept().await;
                read_flush_request(&mut pipe).await.unwrap();
                write_ack(&mut pipe, Ack::Unconfirmed).await;
            };
            timeout(Duration::from_secs(3), async {
                tokio::join!(client, serve)
            })
            .await
            .unwrap();
        }
    });
}

async fn connect(profile: &Path, kind: Pipe) -> Result<NamedPipeClient> {
    Ok(connect_with_pid(profile, kind).await?.0)
}

async fn connect_with_pid(profile: &Path, kind: Pipe) -> Result<(NamedPipeClient, u32)> {
    let name = kind.name(profile);
    loop {
        match ClientOptions::new().open(&name) {
            Ok(p) => {
                let module = match kind {
                    Pipe::SpaceInput | Pipe::SpaceClip => Module::SpaceData,
                    Pipe::Flush | Pipe::HostNotice | Pipe::MonitorClick => Module::SpaceTome,
                    Pipe::SpaceMonitor => Module::SpaceMonitor,
                };
                let exe = module.companion(&std::env::current_exe()?);
                let pid = verified_server_pid(p.as_handle(), &exe)?;
                if kind == Pipe::MonitorClick {
                    // The no-activate readout received the user's click.
                    // Permission is advisory; never drop or retry a toggle
                    // because of a grant. The host verifies the resulting UI.
                    space_platform::activation::grant(pid);
                }
                return Ok((p, pid));
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                tokio::time::sleep(Duration::from_millis(8)).await
            }
            Err(e) => return Err(e.into()),
        }
    }
}

async fn read_ack(pipe: &mut NamedPipeClient) -> Result<Ack> {
    Ok(Ack::from_byte(pipe.read_u8().await?))
}

// Separate from the recording channel. Binary data never enters the HTTP API.
pub async fn clip_client(profile: &Path) -> Result<NamedPipeClient> {
    timeout(
        Duration::from_millis(1200),
        connect(profile, Pipe::SpaceClip),
    )
    .await?
}

pub async fn clip_read(pipe: &mut (impl tokio::io::AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let n = pipe.read_u32_le().await? as usize;
    ensure!(
        (1..=space_protocol::CLIP_BYTES).contains(&n),
        "无效的剪藏数据"
    );
    let mut data = vec![0; n];
    pipe.read_exact(&mut data).await?;
    Ok(data)
}

pub async fn clip_write(
    pipe: &mut (impl tokio::io::AsyncWrite + Unpin),
    data: &[u8],
) -> Result<()> {
    ensure!(
        (1..=space_protocol::CLIP_BYTES).contains(&data.len()),
        "剪藏内容过大"
    );
    pipe.write_u32_le(data.len() as u32).await?;
    pipe.write_all(data).await?;
    Ok(())
}

pub async fn write_ack(pipe: &mut NamedPipeServer, ack: Ack) {
    if pipe.write_u8(ack as u8).await.is_ok() {
        // Give the client a chance to consume the byte before closing the pipe.
        let _ = timeout(Duration::from_millis(250), pipe.read_u8()).await;
    }
}

pub async fn submit(profile: &Path, body: &[u8]) -> Result<Ack> {
    let header = encode_length(body.len()).context("批次长度异常")?;
    timeout(Duration::from_secs(8), async {
        let mut p = connect(profile, Pipe::SpaceInput).await?;
        p.write_all(&header).await?;
        p.write_all(body).await?;
        read_ack(&mut p).await
    })
    .await?
}

async fn probe((mut pipe, pid): (NamedPipeClient, u32), expected_pid: Option<u32>) -> Result<()> {
    ensure!(expected_pid.is_none_or(|id| id == pid), "服务进程已变更");
    pipe.write_all(&RECORDING_PROBE).await?;
    ensure!(
        read_ack(&mut pipe).await? == Ack::Confirmed,
        "统计写入尚未就绪"
    );
    Ok(())
}

/// Require a successful writer transaction on the verified endpoint.
/// The supervisor knows its child PID. Offline restore only knows the installation.
pub async fn recording_ready(profile: &Path, expected_pid: Option<u32>) -> Result<()> {
    timeout(Duration::from_millis(1600), async {
        probe(
            connect_with_pid(profile, Pipe::SpaceInput).await?,
            expected_pid,
        )
        .await
    })
    .await?
}

pub enum InputRequest {
    Probe,
    Batch(Vec<u8>),
}

pub async fn read_input(pipe: &mut NamedPipeServer) -> Result<InputRequest> {
    timeout(Duration::from_secs(5), async {
        let mut header = [0; 4];
        pipe.read_exact(&mut header).await?;
        if header == RECORDING_PROBE {
            return Ok(InputRequest::Probe);
        }
        let n = decode_length(header).context("批次大小无效")?;
        let mut body = vec![0; n];
        pipe.read_exact(&mut body).await?;
        Ok(InputRequest::Batch(body))
    })
    .await?
}

pub async fn read_batch(pipe: &mut NamedPipeServer) -> Result<Vec<u8>> {
    match read_input(pipe).await? {
        InputRequest::Batch(body) => Ok(body),
        InputRequest::Probe => anyhow::bail!("批次大小无效"),
    }
}

#[tokio::test]
async fn input_probe_requires_the_expected_writer_and_its_confirmation() -> Result<()> {
    let kind = Pipe::SpaceInput;
    let pid = std::process::id();
    for (expected, ack) in [
        (Some(pid), Ack::Confirmed),
        (None, Ack::Confirmed),
        (Some(pid), Ack::Unconfirmed),
        (Some(0), Ack::Confirmed),
    ] {
        let root = std::env::temp_dir().join(space_platform::random_id()?);
        let mut pipe = server(&root, kind, true)?;
        let client = ClientOptions::new().open(kind.name(&root))?;
        pipe.connect().await?;
        let actual = verified_server_pid(client.as_handle(), &std::env::current_exe()?)?;
        let serve = async {
            let input = read_input(&mut pipe).await;
            if expected == Some(0) {
                assert!(input.is_err()); // Wrong PID: no bytes sent.
            } else {
                assert!(matches!(input, Ok(InputRequest::Probe)));
                write_ack(&mut pipe, ack).await;
            }
        };
        let (result, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(probe((client, actual), expected), serve)
        })
        .await?;
        assert_eq!(result.is_ok(), expected != Some(0) && ack == Ack::Confirmed);
    }
    // A same-user process with the right PID but the wrong executable must fail.
    let root = std::env::temp_dir().join(space_platform::random_id()?);
    let _impostor = server(&root, kind, true)?;
    assert!(recording_ready(&root, Some(pid)).await.is_err());
    Ok(())
}

#[tokio::test]
async fn probe_is_never_a_batch_or_settings_request() -> Result<()> {
    let root = std::env::temp_dir().join(space_platform::random_id()?);
    for kind in [Pipe::SpaceInput, Pipe::SpaceMonitor] {
        let mut pipe = server(&root, kind, true)?;
        let mut client = ClientOptions::new().open(kind.name(&root))?;
        pipe.connect().await?;
        if kind == Pipe::SpaceMonitor {
            client.write_all(&RECORDING_PROBE).await?;
            assert!(read_batch(&mut pipe).await.is_err());
            continue;
        }
        for bad in [[0; 4], [255; 4], *b"RDY2"] {
            client.write_all(&bad).await?;
            assert!(read_input(&mut pipe).await.is_err());
        }
        client.write_all(&4u32.to_le_bytes()).await?;
        client.write_all(&RECORDING_PROBE).await?;
        assert!(
            matches!(read_input(&mut pipe).await?, InputRequest::Batch(b) if b == RECORDING_PROBE)
        );
    }
    Ok(())
}

pub async fn flush(profile: &Path) -> Result<Ack> {
    timeout(Duration::from_millis(1600), async {
        let mut p = connect(profile, Pipe::Flush).await?;
        p.write_u8(FLUSH_REQUEST).await?;
        read_ack(&mut p).await
    })
    .await?
}

pub async fn read_flush_request(pipe: &mut NamedPipeServer) -> Result<()> {
    let byte = timeout(Duration::from_millis(600), pipe.read_u8()).await??;
    ensure!(byte == FLUSH_REQUEST, "无效的统计保存请求");
    Ok(())
}

pub async fn drain_pending(profile: &Path) -> Result<space_storage::delivery::DrainStatus> {
    // The keyboard and clipboard checkpoint workers share one outbox.
    static DRAIN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _owner = DRAIN.lock().await;
    space_storage::delivery::drain_pending(profile, |body| async move {
        Ok(submit(profile, &body).await? == Ack::Confirmed)
    })
    .await
}

/// One authenticated, size-bounded editor exchange. The client closes only after
/// reading the complete reply so that the server can safely release its instance.
pub async fn space_monitor(profile: &Path, body: &[u8]) -> Result<Vec<u8>> {
    timeout(Duration::from_secs(4), async {
        let mut pipe = connect(profile, Pipe::SpaceMonitor).await?;
        pipe.write_all(&encode_length(body.len()).context("设置过长")?)
            .await?;
        pipe.write_all(body).await?;
        let mut header = [0; 4];
        pipe.read_exact(&mut header).await?;
        let mut data = vec![0; decode_length(header).context("机况回复异常")?];
        pipe.read_exact(&mut data).await?;
        Ok(data)
    })
    .await?
}
/// Only an authenticated, size-checked command can obtain a reply handle.
/// The consumer decides when its response is ready, including deferred reads.
pub struct MonitorResponse(NamedPipeServer);

pub async fn serve_monitor<T: Send + 'static>(
    mut pipe: NamedPipeServer,
    handle: impl FnOnce(&[u8]) -> Result<T> + Send + 'static,
) -> Result<(MonitorResponse, T)> {
    let host = Module::SpaceTome.companion(&std::env::current_exe()?);
    space_platform::pipe::verify_client(pipe.as_handle(), &host)?;
    let data = read_batch(&mut pipe).await?;
    // The authenticated request is processed serially, outside the I/O worker.
    let reply = tokio::task::spawn_blocking(move || handle(&data)).await??;
    Ok((MonitorResponse(pipe), reply))
}
impl MonitorResponse {
    pub async fn send(self, reply: &[u8]) -> Result<()> {
        let mut pipe = self.0;
        let header = encode_length(reply.len()).context("机况回复过长")?;
        timeout(Duration::from_secs(2), async {
            pipe.write_all(&header).await?;
            pipe.write_all(reply).await?;
            let _ = pipe.read_u8().await;
            Ok::<_, std::io::Error>(())
        })
        .await??;
        Ok(())
    }
}

// A separate authenticated channel accepts only these two actions, never
// arbitrary command IDs. Do not retry an ambiguous toggle.
pub async fn readout_click(profile: &Path, action: ReadoutClick) -> Result<()> {
    timeout(Duration::from_millis(750), async {
        let mut pipe = connect(profile, Pipe::MonitorClick).await?;
        pipe.write_u8(action as u8).await?;
        ensure!(read_ack(&mut pipe).await? == Ack::Confirmed);
        Ok(())
    })
    .await?
}
pub async fn read_click(pipe: &mut NamedPipeServer) -> Result<ReadoutClick> {
    let exe = Module::SpaceMonitor.companion(&std::env::current_exe()?);
    space_platform::pipe::verify_client(pipe.as_handle(), &exe)?;
    let code = timeout(Duration::from_millis(500), pipe.read_u8()).await??;
    match code {
        1 => Ok(ReadoutClick::Network),
        2 => Ok(ReadoutClick::Settings),
        _ => anyhow::bail!("无效的机况读数操作"),
    }
}

// One short text message, no executable commands. Verify both endpoints using
// their installed paths just as we do for the settings pipe.
const NOTICE_MAX: usize = 2048;
pub async fn host_notice(profile: &Path, text: &str) -> Result<()> {
    ensure!((1..=NOTICE_MAX).contains(&text.len()) && !text.contains('\0'));
    timeout(Duration::from_secs(2), async {
        let mut pipe = connect(profile, Pipe::HostNotice).await?;
        pipe.write_u16_le(text.len() as u16).await?;
        pipe.write_all(text.as_bytes()).await?;
        ensure!(read_ack(&mut pipe).await? == Ack::Confirmed);
        Ok(())
    })
    .await?
}

#[derive(Debug)]
pub struct HostNotice {
    pub title: &'static str,
    pub text: String,
}

// Only the host assigns titles. The sender cannot name a different module.
pub async fn read_host_notice(
    pipe: &mut NamedPipeServer,
    allowed: &[(Module, &'static str)],
) -> Result<HostNotice> {
    let host = std::env::current_exe()?;
    let &(_, title) = allowed
        .iter()
        .find(|(module, _)| {
            space_platform::pipe::verify_client(pipe.as_handle(), &module.companion(&host)).is_ok()
        })
        .context("未授权的通知来源")?;
    timeout(Duration::from_secs(1), async {
        let len = pipe.read_u16_le().await? as usize;
        ensure!((1..=NOTICE_MAX).contains(&len));
        let mut buffer = vec![0; len];
        pipe.read_exact(&mut buffer).await?;
        let text = String::from_utf8(buffer)?;
        ensure!(!text.contains('\0'));
        Ok(HostNotice { title, text })
    })
    .await?
}
