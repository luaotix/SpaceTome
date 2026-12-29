//! Query the focused editor and verify selection stability before dispatch.
use super::{require, Check, Result, SelectionResult, Snapshot, CHANGED, UNKNOWN};
use space_platform::com::{self, automation::*, Com};
use std::time::Duration;

const EDIT: i32 = 50004;
const DOCUMENT: i32 = 50030;
const WINDOW: i32 = 50032;
const PANE: i32 = 50033;

trait EditorSearch {
    fn resolve(&self, focus: &Com<Element>) -> Result<Option<Com<Pattern>>>;
    fn became_editor(
        &self,
        client: &Com<Client>,
        previous: &Com<Element>,
        focus: &Com<Element>,
    ) -> Result<bool>;
}
impl EditorSearch for Com<Walker> {
    fn resolve(&self, focus: &Com<Element>) -> Result<Option<Com<Pattern>>> {
        let mut node = focus.clone();
        for _ in 0..8 {
            let kind = node.kind().known()?;
            if kind == WINDOW {
                break;
            }
            if let Some(pattern) = node.text_pattern().known()? {
                return Ok(Some(pattern));
            }
            if kind == DOCUMENT {
                // Chromium can put the only TextPattern on a nested Document.
                // Do not search through other documents or sibling frames.
                if let Some(child) = self.first(&node).known()? {
                    if child.kind().known()? == DOCUMENT && self.next(&child).known()?.is_none() {
                        return child.text_pattern().known();
                    }
                }
                break;
            }
            let Some(next) = self.parent(&node).known()? else {
                break;
            };
            node = next;
        }
        Ok(None)
    }
    fn became_editor(
        &self,
        client: &Com<Client>,
        previous: &Com<Element>,
        focus: &Com<Element>,
    ) -> Result<bool> {
        if previous.kind().known()? != PANE || !matches!(focus.kind().known()?, EDIT | DOCUMENT) {
            return Ok(false);
        }
        let mut node = focus.clone();
        for _ in 0..8 {
            let Some(next) = self.parent(&node).known()? else {
                break;
            };
            if client.same(previous, &next).map_err(|_| CHANGED)? {
                return Ok(true);
            }
            if next.kind().known()? == WINDOW {
                break;
            }
            node = next;
        }
        Ok(false)
    }
}

trait SelectedText {
    fn selected(&self) -> Result<Option<String>>;
}
impl SelectedText for Com<Range> {
    fn selected(&self) -> Result<Option<String>> {
        match self.compare(0, self, 1).known()? {
            0 => Ok(None),
            n if n < 0 => {
                let text = self.text().known()?;
                require(!text.is_empty(), UNKNOWN)?;
                Ok(Some(text))
            }
            _ => Err(UNKNOWN.into()),
        }
    }
}

pub(super) fn read(check: &Check<'_>) -> Result<Snapshot> {
    read_with(check, Com::<Client>::focus)
}

fn read_with(
    check: &Check<'_>,
    acquire: impl Fn(&Com<Client>) -> com::Result<Com<Element>> + 'static,
) -> Result<Snapshot> {
    let client = Com::<Client>::new().known()?;
    let walker = client.walker().known()?;
    let mut previous: Option<(Com<Element>, bool)> = None;
    for delay in [0, 35, 65, 100] {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        check()?;
        let focus = acquire(&client).known()?;
        if let Some((last, missing)) = &previous {
            require(
                client.same(last, &focus).map_err(|_| CHANGED)?
                    || (*missing && walker.became_editor(&client, last, &focus)?),
                CHANGED,
            )?;
        }
        let pattern = walker.resolve(&focus)?;
        previous = Some((focus.clone(), pattern.is_none()));
        let Some(pattern) = pattern else { continue };
        let Some(range) = pattern.read_range().known()? else {
            continue;
        };
        let selected = range.selected()?;
        let original = selected.clone();
        check()?;
        let verify = move || {
            require(
                client
                    .same(&focus, &acquire(&client).known()?)
                    .map_err(|_| CHANGED)?,
                CHANGED,
            )?;
            let current = pattern.read_range().known()?.ok_or(CHANGED)?;
            require(
                range.compare(0, &current, 0).known()? == 0
                    && range.compare(1, &current, 1).known()? == 0
                    && current.selected()? == original,
                CHANGED,
            )
        };
        return Ok(Snapshot {
            clipboard: None,
            selected,
            verify: Box::new(verify),
        });
    }
    Err(UNKNOWN.into())
}

#[cfg(test)]
pub(super) fn read_test_window(hwnd: isize, check: &Check<'_>) -> Result<Snapshot> {
    read_with(check, move |client| client.element_from_handle(hwnd))
}
