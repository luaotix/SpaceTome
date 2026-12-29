//! No View borrow crosses a native nested message loop. A confirmation
//! owns its continuation, so remote commands cannot discard the draft.
use super::*;

pub(super) enum Prompt {
    Menu(Hit, context::Painter),
    Warning(&'static str),
    Discard(bool),
    DiscardTag,
    Delete(Hit, usize),
}

impl View {
    pub(super) fn warning(&mut self, text: &'static str) {
        self.flow.prompt = Some(Prompt::Warning(text));
    }
    pub(super) unsafe fn replace_fonts(&mut self) {
        let next = std::rc::Rc::new(Fonts::new(self.dpi, &self.look.style));
        let _old = std::mem::replace(&mut self.fonts, next);
        self.layout();
    }
    pub(super) unsafe fn valid_previous(&self, h: HWND) -> bool {
        h != 0
            && h != self.h
            && IsWindow(h) != 0
            && IsWindowVisible(h) != 0
            && GetAncestor(h, GA_ROOTOWNER) != self.h
    }
    pub(super) unsafe fn remember_foreground(&mut self) {
        let h = GetForegroundWindow();
        if self.valid_previous(h) {
            self.previous = h;
        } else if !shown(self.h) || IsIconic(self.h) != 0 {
            self.previous = 0;
        }
    }
}

unsafe fn confirm(h: HWND, msg: &str) -> bool {
    MessageBoxW(
        h,
        wide(msg).as_ptr(),
        wide("文匣").as_ptr(),
        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
    ) == IDYES
}

pub(super) unsafe fn with_view<T>(work: impl FnOnce(&mut View) -> T) -> Option<T> {
    let (value, h, mut prompt) = VIEW.with(|slot| {
        let mut guard = slot.try_borrow_mut().ok()?;
        let view = guard.as_mut()?;
        let value = work(view);
        let prompt = if view.flow.modal {
            None
        } else {
            view.flow.prompt.take()
        };
        if prompt.is_some() {
            view.flow.modal = true;
        }
        Some((value, view.h, prompt))
    })?;
    while let Some(request) = prompt {
        let apply: Box<dyn FnOnce(&mut View)> = match request {
            Prompt::Menu(hit, painter) => {
                let choice = painter.menu(h);
                Box::new(move |v| v.context_choice(hit, choice, false))
            }
            Prompt::Warning(text) => {
                ask(h, text, Question::SnippetError);
                Box::new(|_| {})
            }
            Prompt::Discard(close) => {
                let discard = confirm(h, "放弃尚未保存的修改？");
                Box::new(move |v| {
                    if discard {
                        v.leave_edit();
                        if close {
                            PostQuitMessage(0);
                        }
                    } else {
                        SetFocus(v.editor);
                    }
                })
            }
            Prompt::DiscardTag => {
                let discard = confirm(h, "放弃尚未保存的标签修改并关闭文匣？");
                Box::new(move |v| {
                    if discard {
                        PostQuitMessage(0);
                    } else {
                        SetFocus(v.name_box);
                    }
                })
            }
            Prompt::Delete(hit, choice) => {
                let message = if matches!(hit, Hit::Row(_)) {
                    "删除这条短语？"
                } else {
                    "删除这个标签？其中的短语会保留。"
                };
                let remove = confirm(h, message);
                Box::new(move |v| {
                    if remove {
                        v.context_choice(hit, choice, true);
                    }
                })
            }
        };
        prompt = VIEW.with(|slot| {
            let mut guard = slot.try_borrow_mut().ok()?;
            let view = guard.as_mut().filter(|v| v.h == h)?;
            apply(view);
            view.update();
            let request = view.flow.prompt.take();
            view.flow.modal = request.is_some();
            request
        });
    }
    Some(value)
}
