//! Test-only adapter. It has no hooks and rejects profiles outside .artifacts.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use space_core::{
    aggregate::{Moment, Physical, Totals},
    engine::{Action, Engine, Modes},
};
use space_platform::random_id;
use space_storage::delivery;
use std::{io::Read, path::PathBuf};
fn key(name: &str) -> Result<u16> {
    Ok(match name {
        "-" => 189,
        "=" => 187,
        "Space" => 32,
        "F13" => 124,
        "F14" => 125,
        "F15" => 126,
        "Backspace" => 8,
        "LCtrl" => 162,
        "RShift" => 161,
        "LWin" => 91,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0] as u16,
        _ => anyhow::bail!("unknown key"),
    })
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let p = PathBuf::from(std::env::args_os().nth(1).context("profile")?).canonicalize()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(".artifacts")
        .canonicalize()?;
    ensure!(p.starts_with(root) && p.file_name().unwrap().to_string_lossy().starts_with("run-"));
    let option = std::env::args().nth(2);
    if matches!(option.as_deref(), Some("--submit" | "--cut" | "--unread")) {
        use std::io::Write;
        use std::os::windows::io::AsHandle;
        use tokio::io::AsyncWriteExt;
        let mut body = String::new();
        if option.as_deref() == Some("--unread") {
            std::io::stdin().read_line(&mut body)?;
            body.pop();
        } else {
            std::io::stdin().read_to_string(&mut body)?;
        }
        if option.as_deref() == Some("--submit") {
            std::io::stdout()
                .write_all(&[space_transport::submit(&p, body.as_bytes()).await? as u8])?;
            return Ok(());
        }
        let mut channel = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(space_protocol::Pipe::SpaceInput.name(&p))?;
        space_platform::pipe::verify_server(
            channel.as_handle(),
            &std::env::current_exe()?.with_file_name("SpaceData.exe"),
        )?;
        channel
            .write_all(&space_protocol::encode_length(body.len()).context("length")?)
            .await?;
        if option.as_deref() == Some("--cut") {
            channel.write_all(&body.as_bytes()[..5]).await?;
        } else {
            channel.write_all(body.as_bytes()).await?;
            std::io::stdin().read_line(&mut String::new())?;
        }
        return Ok(());
    }
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let cases: Vec<Value> = serde_json::from_str(&input)?;
    let mut counts = Totals::new(random_id()?, space_keys::local_offset);
    let mut decisions = vec![];
    for row in cases {
        let mut engine = Engine::for_split(Modes {
            split: true,
            word: row["word"] == true,
            third: false,
        });
        let t = Moment {
            date: row["date"]
                .as_str()
                .context("date")?
                .replace('-', "")
                .parse()?,
            hour: 23,
            ms: 50000,
        };
        let keys = row["keys"].as_array().context("keys")?;
        for down in [true, false] {
            for i in 0..keys.len() {
                let vk = key(keys[if down { i } else { keys.len() - 1 - i }]
                    .as_str()
                    .context("key")?)?;
                counts.edge(
                    t,
                    "navigation-test",
                    &engine,
                    Physical {
                        vk,
                        scan: 0,
                        extended: false,
                    },
                    down,
                );
                let action = engine.edge(vk, down);
                if let Some(g) = engine.gesture {
                    counts.action(t, g);
                    if g.id != 0 {
                        let Action::Chord(output) = action else {
                            anyhow::bail!("Expected navigation")
                        };
                        counts.injected(t, output.split('+').count() as i64);
                        decisions.push(json!({"action":g.id,"handled":true,"output":output,"side":g.side,"binding":g.binding}));
                    }
                }
            }
        }
    }
    let batches = counts.drain();
    delivery::stage(&p, &batches)?;
    if std::env::args().nth(2).as_deref() != Some("--offline") {
        ensure!(
            space_transport::drain_pending(&p).await? == delivery::DrainStatus::Complete,
            "uncommitted"
        );
    }
    println!(
        "{}",
        json!({"decisions":decisions,"batches":batches.iter().map(|b|serde_json::to_string(b).unwrap()).collect::<Vec<_>>()})
    );
    Ok(())
}

space_core::mark_edition!();
