//! Account for all real window factories and custom menus, including calls
//! through the shared popup constructor. Windows controls inherit their form.
use super::*;
const ENTRY: &[&str] = &[
    "CreateWindowExW",
    "CreateWindowExA",
    "CreateWindowW",
    "CreateWindowA",
    "CreateDialogParamW",
    "CreateDialogIndirectParamW",
    "DialogBoxParamW",
    "DialogBoxIndirectParamW",
    "TrackPopupMenu",
    "TrackPopupMenuEx",
    "CreatePopupMenu",
    "popup",
    "create_view",
    "create_editor",
];
#[derive(Default)]
struct Windows {
    function: String,
    calls: Vec<String>,
    aliases: BTreeMap<String, String>,
}
impl<'a> Visit<'a> for Windows {
    fn visit_item_mod(&mut self, v: &'a syn::ItemMod) {
        if !test_only(&v.attrs) {
            visit::visit_item_mod(self, v)
        }
    }
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if !test_only(&f.attrs) {
            let outer = std::mem::replace(&mut self.function, f.sig.ident.to_string());
            self.visit_block(&f.block);
            self.function = outer;
        }
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        if !test_only(&f.attrs) {
            let outer = std::mem::replace(&mut self.function, f.sig.ident.to_string());
            self.visit_block(&f.block);
            self.function = outer;
        }
    }
    fn visit_use_rename(&mut self, v: &'a syn::UseRename) {
        self.aliases
            .insert(v.rename.to_string(), v.ident.to_string());
    }
    fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
        if let Expr::Path(v) = c.func.as_ref() {
            let key = v.path.segments.last().unwrap().ident.to_string();
            let key = self.aliases.get(&key).unwrap_or(&key);
            if key.as_bytes()[0].is_ascii_lowercase() && ENTRY.contains(&key.as_str()) {
                self.calls.push(format!("{}.{}", self.function, key));
            }
        }
        visit::visit_expr_call(self, c);
    }
    fn visit_expr_path(&mut self, v: &'a syn::ExprPath) {
        let key = v.path.segments.last().unwrap().ident.to_string();
        let key = self.aliases.get(&key).unwrap_or(&key);
        if key.as_bytes()[0].is_ascii_uppercase() && ENTRY.contains(&key.as_str()) {
            self.calls.push(format!("{}.{}", self.function, key));
        }
        visit::visit_expr_path(self, v);
    }
}
fn collect_calls(source: &str) -> Vec<String> {
    if !ENTRY.iter().any(|name| source.contains(name)) {
        return Vec::new();
    }
    let mut visitor = Windows::default();
    let file = syn::parse_file(source).unwrap();
    visitor.visit_file(&file);
    visitor.calls.sort();
    visitor.calls
}
// Owner, direct adapter (relative to factory when separate) and binding to check.
// Taskbar and message-only HWNDs have no suite-painted content.
#[rustfmt::skip]
const BINDINGS:&[(&str,&str,&str,&str,&str)]=&[
    ("apps/space-data/devices/window.rs", "run.CreateWindowExW run.CreateWindowExW", "Tools", "", "Module::Tools"),
    ("apps/space-launchers/space_wind_link.rs", "run.CreateWindowExW run.CreateWindowExW", "Tools", "", "Module::Tools"),
    ("apps/space-layout/ui.rs", "child.CreateWindowExW create.CreateWindowExW examples.CreateWindowExW", "Layout", "ui/theme.rs", "Module::Layout"),
    ("apps/space-monitor/display.rs", "refresh.CreateWindowExW", "Taskbar", "", ""),
    ("apps/space-monitor/layout/tests.rs", "check_bar_events.CreateWindowExW check_bar_events.CreateWindowExW check_overlap.CreateWindowExW check_overlap.CreateWindowExW check_readout_restore.CreateWindowExW exercise_overlay.CreateWindowExW exercise_overlay.CreateWindowExW exercise_overlay.TrackPopupMenu exercise_overlay.popup", "IsolatedTest", "", ""),
    ("apps/space-monitor/runtime.rs", "isolated_readout.CreateWindowExW", "Taskbar", "", ""),
    ("apps/space-notes/dialog.rs", "layout.CreateWindowExW run.DialogBoxIndirectParamW", "Notes", "", "skin::ui()"),
    ("apps/space-notes/edit.rs", "create.CreateWindowExW", "Notes", "", "skin::page()"),
    ("apps/space-notes/main.rs", "run.CreateWindowExW run.CreateWindowExW", "Notes", "", "Module::Notes"),
    ("apps/space-notes/menus.rs", "build.popup show_menu.TrackPopupMenu", "Notes", "", "skin::ui()"),
    ("apps/space-notes/snippets.rs", "run.CreateWindowExW run.CreateWindowExW", "Notes", "", "Module::Notes"),
    ("apps/space-notes/snippets/context.rs", "menu.TrackPopupMenu menu.popup", "Notes", "", "skin::ui()"),
    ("apps/space-tome/frame.rs", "create.CreateWindowExW create_menu.popup track.TrackPopupMenu", "Guide+Host", "view.rs", "Module::Guide"),
    ("apps/space-tome/view/notice.rs", "new.CreateWindowExW", "Host", "", "Module::Host"),
    ("apps/space-tome/clip/ui/preview.rs", "ensure.CreateWindowExW", "Clip", "paint.rs", "Module::Clip"),
    ("apps/space-tome/clip/ui/window.rs", "create.CreateWindowExW create.CreateWindowExW", "Clip", "paint.rs", "Module::Clip"),
    ("apps/space-tome/view/panel.rs", "create_editor.create_view create_view.CreateWindowExW popup.create_view", "Owner", "appearance.rs", "fnrepaint("),
    ("apps/space-tome/view/panel/editor/space_monitor.rs", "open_input.CreateWindowExW", "Host", "../editor.rs", "fntheme("),
    ("apps/space-tome/view/panel/launcher/actions.rs", "menu.TrackPopupMenuEx menu.popup", "Host", "", "appearance::host()"),
    ("apps/space-tome/view/panel/launcher/fixture.rs", "exercise.popup", "IsolatedTest", "", ""),
    ("apps/space-tome/view/panel/launcher/glass.rs", "create_surface.CreateWindowExW", "Host", "window.rs", "theme::CHANGED"),
    ("apps/space-tome/view/panel/launcher/window.rs", "create.CreateWindowExW create.create_editor create.popup", "Host", "", "theme::CHANGED"),
    ("apps/space-tome/view/panel/menu.rs", "build.popup", "Host", "", "Module::Host"),
    ("apps/space-tome/view/panel/network.rs", "create.popup", "Network", "network/paint.rs", "Module::Network"),
    ("apps/space-tome/view/panel/space_sound.rs", "create.popup", "Sound", "space_sound/paint.rs", "Module::Sound"),
    ("apps/space-tome/view/picker/editor.rs", "create_window.CreateWindowExW open.CreateWindowExW", "Color", "editor/draw.rs", "Module::Color"),
    ("crates/keys/pairs/tests.rs", "new.CreateWindowExW", "IsolatedTest", "", ""),
    ("crates/monitor-win/appearance/mod.rs", "open.CreateWindowExW", "Taskbar", "", ""),
    ("crates/monitor-win/glass/glass.rs", "bind.CreateWindowExW", "Taskbar", "", ""),
    ("crates/monitor-win/xaml/layout.rs", "bind.CreateWindowExW", "Taskbar", "", ""),
    ("crates/monitor-win/xaml/mod.rs", "begin.CreateWindowExW", "Taskbar", "", ""),
    ("crates/platform/com/drag/receiver.rs", "private_rich_edit.CreateWindowExW", "IsolatedTest", "", ""),
    ("crates/platform/clipboard.rs", "new.CreateWindowExW", "MessageOnly", "", ""),
    ("crates/platform/hint.rs", "ensure_window.CreateWindowExW", "Owner", "", "pubstructStyle"),
    ("crates/platform/picker/mod.rs", "pick_start.CreateWindowExW", "Color", "", "readout.surface"),
    ("crates/platform/window.rs", "popup.CreatePopupMenu", "Owner", "", "CreatePopupMenu("),
];
// Include child controls and presentation-only windows in the review. Adding
// a root or changing an editor factory must account for keyboard routing too.
fn shortcut_owner(path: &str) -> Option<&'static str> {
    Some(match path {
        "apps/space-tome/frame.rs" => "SpaceTome.Help",
        "apps/space-tome/clip/ui/window.rs" => "SpaceTome.Clip",
        "apps/space-tome/clip/ui/preview.rs" => "preview",
        "apps/space-tome/view/panel/launcher/window.rs" => "SpaceTome.Launcher",
        "apps/space-tome/view/panel/network.rs" => "SpaceMonitor.Network",
        "apps/space-tome/view/panel/space_sound.rs" => "SpaceSound.Panel",
        "apps/space-tome/view/picker/editor.rs" => "SpaceTome.ColorStudio",
        "crates/platform/picker/mod.rs" => "SpaceTome.Picker",
        "apps/space-tome/view/panel.rs" | "apps/space-tome/view/panel/editor/space_monitor.rs" => {
            "child"
        }
        "apps/space-tome/view/notice.rs" | "apps/space-tome/view/panel/launcher/glass.rs" => {
            "passive"
        }
        _ => return None,
    })
}

fn check_shortcuts(
    path: &str,
    calls: &[String],
    source: &str,
    policy: &str,
    surface: &str,
) -> bool {
    if !(path.starts_with("apps/space-tome/") || path == "crates/platform/picker/mod.rs")
        || calls
            .iter()
            .all(|c| c.contains("Menu") || matches!(c.as_str(), "menu.popup" | "build.popup"))
    {
        return true;
    }
    match shortcut_owner(path) {
        None => false,
        Some("child" | "passive") => true,
        Some("preview") => {
            source.contains("SpaceTome.Clip.Preview")
                && source.contains("WS_EX_NOACTIVATE")
                && source.contains("WS_EX_TRANSPARENT")
                && source.contains("MA_NOACTIVATE")
                && surface.contains("SWP_NOACTIVATE")
                && source.contains("HTTRANSPARENT")
        }
        Some(class) => source.contains(class) && policy.contains(&format!("\"{class}\"=>Self::")),
    }
}

#[test]
fn shortcut_ownership_rejects_missing_or_unrouted_roots() {
    let calls = collect_calls("fn open(){unsafe{CreateWindowExW();}}");
    let preview = "apps/space-tome/clip/ui/preview.rs";
    let passive =
        "SpaceTome.Clip.Preview WS_EX_NOACTIVATE WS_EX_TRANSPARENT HTTRANSPARENT MA_NOACTIVATE";
    let show = "SWP_NOACTIVATE";
    assert!(check_shortcuts(preview, &calls, passive, "", show));
    for guard in passive.split_whitespace() {
        assert!(!check_shortcuts(
            preview,
            &calls,
            &passive.replace(guard, ""),
            "",
            show
        ));
    }
    // Moving or resizing the popup must remain nonactivating even if the
    // creation site still mentions the same flag.
    assert!(!check_shortcuts(
        preview,
        &calls,
        &format!("{passive} {show}"),
        "",
        ""
    ));
    let color = "apps/space-tome/view/picker/editor.rs";
    let policy = "\"SpaceTome.ColorStudio\"=>Self::Color";
    assert!(check_shortcuts(
        color,
        &calls,
        "SpaceTome.ColorStudio",
        policy,
        ""
    ));
    assert!(!check_shortcuts(
        color,
        &calls,
        "SpaceTome.ColorStudio",
        "",
        ""
    ));
    assert!(!check_shortcuts(
        "apps/space-tome/new.rs",
        &calls,
        "SpaceTome.ColorStudio",
        policy,
        ""
    ));
    assert!(!check_shortcuts(
        color,
        &calls,
        "SpaceTome.Renamed",
        policy,
        ""
    ));
}
#[test]
fn factories() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let mut paths = vec![];
    for dir in ["apps", "crates"] {
        collect(root, &root.join(dir), &mut paths)
    }
    let mut pending: BTreeMap<_, _> = BINDINGS.iter().map(|row| (row.0, row)).collect();
    assert_eq!(pending.len(), BINDINGS.len());
    let registry =
        syn::parse_file(&fs::read_to_string(root.join("crates/theme/lib.rs")).unwrap()).unwrap();
    let modules = registry
        .items
        .iter()
        .find_map(|v| match v {
            syn::Item::Enum(e) if e.ident == "Module" => Some(&e.variants),
            _ => None,
        })
        .unwrap();
    let descriptors = registry
        .items
        .iter()
        .find_map(|v| match v {
            syn::Item::Static(s) if s.ident == "MODULES" => Some(code(&s.expr)),
            _ => None,
        })
        .unwrap();
    for v in modules {
        let name = v.ident.to_string();
        assert!(
            name == "Host" || descriptors.contains(&format!("Module::{name},")),
            "missing module policy for {name}"
        );
        assert!(
            BINDINGS
                .iter()
                .any(|row| row.2.split('+').any(|m| m == name)),
            "missing window adapter for {name}"
        );
    }
    let dispatch = fs::read_to_string(root.join("apps/space-tome/shortcuts/routing.rs")).unwrap();
    let routing = syn::parse_file(&dispatch)
        .unwrap()
        .into_token_stream()
        .to_string()
        .replace(' ', "");
    for path in paths {
        let source = fs::read_to_string(root.join(&path)).unwrap();
        let calls = collect_calls(&source);
        if calls.is_empty() {
            continue;
        }
        let Some(&(_, expected, owner, relative, binding)) = pending.remove(path.as_str()) else {
            panic!("unregistered window factory {path}: {calls:?}. Register its owner and theme adapter in tests/boundaries/themes.rs")
        };
        assert_eq!(
            calls.join(" "),
            expected,
            "review new or changed {owner} windows in {path}"
        );
        if owner != "IsolatedTest" {
            let surface = if shortcut_owner(&path) == Some("preview") {
                fs::read_to_string(root.join(&path).with_extension("").join("surface.rs")).unwrap()
            } else {
                String::new()
            };
            assert!(check_shortcuts(&path, &calls, &source, &routing, &surface),
                "{path}: declare keyboard ownership and paste policy in shortcuts/routing.rs and tests/boundaries/themes.rs");
        }
        if binding.is_empty() {
            assert!(matches!(owner, "Taskbar" | "MessageOnly" | "IsolatedTest"));
            continue;
        }
        let source = if relative.is_empty() {
            source
        } else {
            fs::read_to_string(root.join(&path).parent().unwrap().join(relative)).unwrap()
        };
        let src = code(&syn::parse_file(&source).unwrap());
        assert!(
            src.contains(binding),
            "{path}: missing {owner} adapter {binding}"
        );
    }
    assert!(
        pending.is_empty(),
        "obsolete theme registrations {:?}",
        pending.keys()
    );
}
#[test]
fn catches_new_windows_and_aliased_menus() {
    let source = r#"use win::TrackPopupMenuEx as show;
        fn panel(){unsafe{CreateWindowExW();show();popup();}}
        #[cfg(test)] fn fixture(){popup();}
        fn text(){let note="CreateWindowExW()";}
    "#;
    assert_eq!(
        collect_calls(source),
        [
            "panel.CreateWindowExW",
            "panel.TrackPopupMenuEx",
            "panel.popup"
        ]
    );
}
