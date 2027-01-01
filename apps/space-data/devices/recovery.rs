//! One request over inherited pipes. No window, long-lived listener, or
//! command-line option that carries backup data or authorizes a restore.
use super::*;
use crate::protection::restore;
use space_storage::{
    config,
    install::Module,
    protection::{recovery::*, Scope},
};
use std::{io, os::windows::io::AsHandle};

pub(crate) fn serve() -> Result<()> {
    let exe = std::env::current_exe()?;
    let root = space_storage::install::root_for(&exe).context("找不到主程序")?;
    let host = Module::SpaceTome.checked(root)?;
    let (input, output) = (io::stdin(), io::stdout());
    let owner = space_platform::pipe::verified_server_pid(input.as_handle(), &host)?;
    ensure!(
        space_platform::pipe::verified_server_pid(output.as_handle(), &host)? == owner,
        "备份通道不匹配"
    );
    let profile = space_storage::workspace(exe.parent().unwrap())?;
    let request = receive(input.lock(), REQUEST_LIMIT)?;
    let reply: Reply = match handle(&profile, owner, request) {
        Ok(None) => return Ok(()), // after shutdown the new host owns the result
        Ok(Some(page)) => Ok(page),
        Err(error) => Err(format!("{error:#}")),
    };
    send_reply(output.lock(), reply, REPLY_LIMIT)
}

fn handle(profile: &Path, owner: u32, request: Request) -> Result<Option<Page>> {
    let scope = request.scope;
    ensure!(scope != Scope::History, "剪藏历史不支持整体恢复");
    let versions = restore::versions_for(profile, scope)?;
    if versions.is_empty() && matches!(request.action, Action::Browse(None)) {
        return Ok(Some(Page {
            versions: vec![],
            active: 0,
            preview: Err("暂无备份".into()),
        }));
    }
    let chosen = match &request.action {
        Action::Browse(v) => v.as_ref(),
        Action::Apply { token, .. } => Some(token),
    };
    let active = if let Some(token) = chosen {
        versions
            .iter()
            .position(|v| v.header.token == *token)
            .context("备份已轮换，请刷新版本后重新选择")?
    } else {
        0
    };
    let version = versions.get(active).context("没有可用的备份")?;
    let Action::Apply {
        selected,
        overwrites,
        ..
    } = request.action
    else {
        let preview = version.preview(profile).map_err(|e| format!("{e:#}"));
        return Ok(Some(Page {
            versions: versions.into_iter().map(|v| v.header).collect(),
            active,
            preview,
        }));
    };

    let guard = paths::at(profile, &["Runtime", "transfer.lock"])?;
    let _lease = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .share_mode(0)
        .open(&guard)
        .context("正在进行资料迁移或恢复，请结束后再试")?;
    let data = paths::at(profile, &["Data", "SpaceData"])?;
    {
        let db = db::open(&operations::main_file(&data)?, false, false)?;
        let w = Workspace::require(&db)?;
        ensure!(
            w.devices[&w.local].edition == space_core::EDITION
                && runtime::first_state(&db)? == (false, false),
            "请先在迹录数据迁移中确认本机身份"
        );
    }
    let editors = restore::editor_locks(profile, scope)?;
    let preview = version.preview(profile)?;
    ensure!(
        matches!(scope, Scope::Notes | Scope::Wenxia) != selected.is_empty()
            && selected.windows(2).all(|w| w[0] < w[1])
            && selected.iter().all(|&i| i < preview.items.len()),
        "请选择有效的恢复内容"
    );
    ensure!(
        selected
            .iter()
            .filter(|&&i| preview.items[i].exists)
            .eq(overwrites.iter()),
        "同名便笺有变化，请刷新版本后重新确认"
    );

    version.preflight_space(profile)?;
    let file = paths::at(profile, &["Runtime", RESULT])?;
    let publish = |result| -> Result<()> {
        let report = Report { scope, result };
        config::write(&file, &serde_json::to_vec(&report)?)?;
        Ok(())
    };
    let mut stopped = false;
    let result = runtime::offline_for(
        profile,
        Some(owner),
        &|_| {},
        || {
            let _editors = editors;
            // If interrupted, the next launch must never silently repeat the write.
            publish(Err("恢复结果未确认，请核对当前资料和恢复前副本。".into()))?;
            restore::apply(profile, version, &preview, &selected)
        },
        |result| {
            stopped = true;
            let outcome = match result {
                Ok(saved) => Ok(saved
                    .parent()
                    .and_then(Path::file_name)
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()),
                Err(error) => Err(format!("{error:#}")),
            };
            let _ = publish(outcome);
        },
    );
    // Preflight failures go back to the live settings page. Once it exits
    // the only message across the restart is the one-time report.
    if !stopped {
        result?;
    }
    Ok(None)
}
