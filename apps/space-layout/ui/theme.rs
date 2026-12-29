//! Both the title-bar shortcut and the host edit the same module policy.
use super::*;
use space_theme::{Mode, Module, Policy};
pub(super) use space_theme::{Palette, THEMES};
pub(crate) struct Source(space_storage::theme::Source);
impl Source {
    pub(crate) fn open(root: &Path, h: HWND, state: &mut State) -> Self {
        let s = Self(space_storage::theme::Source::open(root, h));
        s.apply(state);
        s
    }
    pub(super) fn motion(&self) -> u8 {
        self.0.resolve(Module::Layout).rim().level()
    }
    fn apply(&self, state: &mut State) {
        let value = self.0.resolve(Module::Layout);
        state.hint_motion = value.rim().level();
        state.inherit = value.follows;
        state.theme = space_theme::index(value.theme.id);
    }
}
impl App {
    pub(crate) fn choose_theme(&mut self, choice: Option<usize>) -> io::Result<()> {
        let source = &mut self.theme_source;
        source.0.refresh();
        let mode = match choice {
            None => Mode::Follow,
            Some(i) => Mode::Fixed(
                THEMES
                    .get(i)
                    .filter(|t| t.available)
                    .ok_or_else(|| io::Error::other("主题不可用"))?
                    .id
                    .into(),
            ),
        };
        let result = source.0.update(|s| {
            s.set(
                Module::Layout,
                Policy {
                    mode,
                    ..Policy::default()
                },
            )
        });
        source.apply(&mut self.state);
        result
    }
    pub(crate) unsafe fn refresh_theme(&mut self) {
        if self.theme_source.0.refresh() {
            self.theme_source.apply(&mut self.state);
            self.ui.hint.recolor(self.hint_style());
            self.refresh_ui();
        }
    }
}
