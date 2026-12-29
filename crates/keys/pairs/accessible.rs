//! Obsidian CodeMirror. Query the focused editor via MSAA and IAccessible2,
//! including the selected inline run obscured by an embedded-object marker.
use super::{
    require, Check, Clipboard, Output, Result, SelectionResult, Send, Snapshot, CHANGED, UNKNOWN,
};
use space_platform::com::{accessible::*, Com};
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;

const DOCUMENT: i32 = 15;
const LINE: i32 = 20;
const TEXT_RUN: i32 = 41;
const EDIT: i32 = 42;
const FOCUSED: i32 = 4;
const UNAVAILABLE: i32 = 1;
const PROTECTED: i32 = 0x20000000;
const READ_ONLY: i32 = 64;

#[derive(PartialEq)]
struct Range {
    id: i32,
    start: i32,
    end: i32,
    text: String,
}
#[derive(PartialEq)]
struct Editor {
    outer: Range,
    line: Option<Range>,
}

fn range(node: &Com<Node>, text: &Com<Text>) -> Result<Range> {
    let id = node.id().known()?;
    let count = text.count().known()?;
    require(id != 0 && matches!(count, 0 | 1), UNKNOWN)?;
    if count == 0 {
        let caret = text.caret().known()?;
        require(caret >= 0, UNKNOWN)?;
        return Ok(Range {
            id,
            start: caret,
            end: caret,
            text: String::new(),
        });
    }
    let (mut start, mut end) = text.selection().known()?;
    require(start >= 0 && end >= 0 && start != end, UNKNOWN)?;
    if end < start {
        std::mem::swap(&mut start, &mut end);
    }
    let content = text.content(start, end).known()?;
    require(!content.is_empty() && !content.contains('\0'), UNKNOWN)?;
    Ok(Range {
        id,
        start,
        end,
        text: content,
    })
}

fn selected_line(element: &Com<Accessible>, offset: i32) -> Result<Option<Range>> {
    let Some(line) = element.child(offset).known()? else {
        return Ok(None);
    };
    if line.role().known()? != LINE {
        return Ok(None);
    }
    let (node, text) = line.text().known()?;
    let mut selected = range(&node, &text)?;
    // Formatted runs may omit raw Markdown syntax. Request the original
    // representation from the editor only after establishing a nonempty range.
    let plain = line.child_count().known()? == 1
        && match line.child(0).known()? {
            Some(run) => run.role().known()? == TEXT_RUN,
            None => false,
        };
    if !plain || selected.text.contains('\u{fffc}') {
        selected.text.clear();
    }
    Ok(Some(selected))
}

fn current(target: HWND) -> Result<Option<Editor>> {
    let element = Com::<Accessible>::focused(target).known()?;
    let state = element.state().known()?;
    require(state & (PROTECTED | UNAVAILABLE) == 0, UNKNOWN)?;
    let role = element.role().known()?;
    let Ok((node, text)) = element.text() else {
        return Ok(None);
    };
    if role == DOCUMENT {
        // A cold Chromium instance defers the editor subtree until the first
        // accessibility query. Never use the outer document as an editor.
        let _ = text.caret();
        return Ok(None);
    }
    if state & FOCUSED == 0 {
        return Ok(None);
    }
    require(role == EDIT && state & READ_ONLY == 0, UNKNOWN)?;
    let outer = range(&node, &text)?;
    let line = if outer.text == "\u{fffc}" {
        selected_line(&element, outer.start)?
    } else {
        None
    };
    Ok(Some(Editor { outer, line }))
}

pub(super) fn read(target: HWND, check: &Check<'_>, send: &Send<'_>) -> Result<Snapshot> {
    for delay in [0, 35, 65, 100, 150, 200, 200] {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        check()?;
        let Some(editor) = current(target)? else {
            continue;
        };
        check()?;
        let mut clipboard = None;
        let text = if editor.outer.start == editor.outer.end {
            None
        } else if !editor.outer.text.contains('\u{fffc}') {
            Some(editor.outer.text.clone())
        } else if let Some(line) = editor.line.as_ref().filter(|line| !line.text.is_empty()) {
            Some(line.text.clone())
        } else {
            let mut saved = Clipboard::save()?;
            let verify = || {
                check()?;
                require(current(target)?.as_ref() == Some(&editor), CHANGED)?;
                check()
            };
            let copy = saved.copy(target, &verify, || send(Output::Copy))?;
            verify()?;
            saved.check()?;
            clipboard = Some(saved);
            Some(copy)
        };
        return Ok(Snapshot {
            clipboard,
            selected: text,
            verify: Box::new(move || require(current(target)?.as_ref() == Some(&editor), CHANGED)),
        });
    }
    Err(UNKNOWN.into())
}
