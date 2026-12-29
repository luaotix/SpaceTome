//! Catch direct work on the paint path. No call graph or expansion of macros.
//! The isolated window tests cover focus, indirect calls and actual hit testing.
use super::*;

const DRAW: &[&str] = &[
    "apps/space-tome/clip/ui/paint",
    "apps/space-tome/view/panel/launcher/draw",
    "apps/space-notes/draw",
    "apps/space-notes/toolbar",
    "apps/space-layout/ui/paint",
];
const LAYOUTS: &[&str] = &[
    "apps/space-tome/clip/ui/layout",
    "apps/space-layout/ui/layout",
];

// GDI changes to a memory DC are expected. Changing an HWND, sending work,
// capturing input or scheduling a future frame belongs to the window owner.
fn changes_window(name: &str) -> bool {
    matches!(
        name,
        "ShowWindow"
            | "ShowWindowAsync"
            | "MoveWindow"
            | "SetWindowPos"
            | "SetWindowPlacement"
            | "SetParent"
            | "SetActiveWindow"
            | "SetForegroundWindow"
            | "SetFocus"
            | "EnableWindow"
            | "SetWindowTextW"
            | "SetWindowTextA"
            | "SetWindowLongW"
            | "SetWindowLongA"
            | "SetWindowLongPtrW"
            | "SetWindowLongPtrA"
            | "PostMessageW"
            | "PostMessageA"
            | "PostThreadMessageW"
            | "PostThreadMessageA"
            | "PostQuitMessage"
            | "SendMessageW"
            | "SendMessageA"
            | "SendMessageTimeoutW"
            | "SendMessageTimeoutA"
            | "SendNotifyMessageW"
            | "SendNotifyMessageA"
            | "SendMessageCallbackW"
            | "SendMessageCallbackA"
            | "SetTimer"
            | "KillTimer"
            | "SetCoalescableTimer"
            | "SetCapture"
            | "ReleaseCapture"
            | "InvalidateRect"
            | "InvalidateRgn"
            | "RedrawWindow"
            | "UpdateWindow"
            | "CreateWindowExW"
            | "CreateWindowExA"
            | "DestroyWindow"
            | "EndDialog"
            | "SetWindowRgn"
            | "UpdateLayeredWindow"
            | "SetLayeredWindowAttributes"
            | "SetDlgItemTextW"
            | "SetDlgItemTextA"
            | "DeferWindowPos"
            | "EndDeferWindowPos"
    )
}

#[derive(Default)]
struct Pages(Vec<String>);
impl Pages {
    fn named(&self, id: &syn::Ident) -> bool {
        matches!(id.to_string().as_str(), "State" | "App" | "Ui" | "View")
            || self.0.iter().any(|name| id == name)
    }
    fn contains(&self, ty: &syn::Type, in_state: bool) -> bool {
        match ty {
            syn::Type::Path(p) => p
                .path
                .segments
                .last()
                .is_some_and(|s| self.named(&s.ident) || in_state && s.ident == "Self"),
            syn::Type::Paren(p) => self.contains(&p.elem, in_state),
            syn::Type::Group(p) => self.contains(&p.elem, in_state),
            _ => false,
        }
    }
}

// Recognise local aliases even if the import follows the drawing code.
impl<'a> Visit<'a> for Pages {
    fn visit_use_rename(&mut self, r: &'a syn::UseRename) {
        if self.named(&r.ident) {
            self.0.push(r.rename.to_string());
        }
    }
    fn visit_item_type(&mut self, t: &'a syn::ItemType) {
        if !test_only(&t.attrs) && self.contains(&t.ty, false) {
            self.0.push(t.ident.to_string());
        }
    }
}

struct Boundary {
    layout: bool,
    pages: Pages,
    in_state: bool,
    violations: Vec<String>,
}

impl Boundary {
    fn name(&mut self, name: &str) {
        if changes_window(name)
            || waits(name)
            || matches!(
                name,
                "sleep"
                    | "Sleep"
                    | "submit"
                    | "save"
                    | "persist"
                    | "configure"
                    | "send"
                    | "try_send"
                    | "ExtractIconExW"
                    | "request"
                    | "rusqlite"
                    | "space_storage"
                    | "fs"
            )
            || self.layout
                && matches!(
                    name,
                    "windows_sys"
                        | "HWND"
                        | "HDC"
                        | "GetDpiForWindow"
                        | "GetClientRect"
                        | "GetFocus"
                        | "GetDlgCtrlID"
                        | "GetPixel"
                )
        {
            self.violations.push(name.to_owned());
        }
    }
}

impl<'a> Visit<'a> for Boundary {
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        if !test_only(&m.attrs) {
            visit::visit_item_mod(self, m);
        }
    }
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_item_fn(self, f);
        }
    }
    fn visit_item_impl(&mut self, implementation: &'a syn::ItemImpl) {
        if test_only(&implementation.attrs) {
            return;
        }
        let outer = self.in_state;
        self.in_state = self.pages.contains(&implementation.self_ty, false);
        visit::visit_item_impl(self, implementation);
        self.in_state = outer;
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        if !test_only(&f.attrs) {
            visit::visit_impl_item_fn(self, f);
        }
    }
    fn visit_signature(&mut self, sig: &'a syn::Signature) {
        // The canvas may own mutable resources, the page is read-only.
        if self.in_state
            && sig
                .receiver()
                .is_some_and(|r| r.mutability.is_some() || r.reference.is_none())
            || self.layout && sig.unsafety.is_some()
        {
            self.violations.push(sig.ident.to_string());
        }
        visit::visit_signature(self, sig);
    }
    fn visit_type_reference(&mut self, reference: &'a syn::TypeReference) {
        if reference.mutability.is_some() && self.pages.contains(&reference.elem, self.in_state) {
            self.violations.push(code(reference));
        }
        visit::visit_type_reference(self, reference);
    }
    fn visit_type_ptr(&mut self, pointer: &'a syn::TypePtr) {
        if pointer.mutability.is_some() && self.pages.contains(&pointer.elem, self.in_state) {
            self.violations.push(code(pointer));
        }
        visit::visit_type_ptr(self, pointer);
    }
    // Check imports too, including grouped imports and renames.
    fn visit_use_tree(&mut self, tree: &'a syn::UseTree) {
        match tree {
            syn::UseTree::Path(p) => self.name(&p.ident.to_string()),
            syn::UseTree::Name(p) if p.ident != "SendMessageW" => self.name(&p.ident.to_string()),
            syn::UseTree::Rename(p) => self.name(&p.ident.to_string()),
            _ => {}
        }
        visit::visit_use_tree(self, tree);
    }
    fn visit_path(&mut self, path: &'a syn::Path) {
        // A plain local (e.g. the dashboard's pending flag) isn't a call.
        // The station predicate reads no data; it identifies isolated UI runs.
        if code(path) != "space_storage::isolated_station" {
            for segment in &path.segments {
                let ident = segment.ident.to_string();
                if changes_window(&ident)
                    || matches!(
                        ident.as_str(),
                        "fs" | "rusqlite" | "space_storage" | "windows_sys" | "HWND" | "HDC"
                    )
                {
                    self.name(&ident);
                }
            }
        }
        visit::visit_path(self, path);
    }
    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        if let Expr::Path(path) = &*call.func {
            if code(path).ends_with("FileIcon::load") || code(path).ends_with("FileIcon::shell") {
                self.violations.push(code(path));
            }
            if let Some(function) = path.path.segments.last() {
                // Clip composites the existing native EDIT under its menu.
                // WM_PRINT copies the control into a DC without changing it.
                if !self.layout
                    && function.ident == "SendMessageW"
                    && call.args.len() == 4
                    && matches!(&call.args[1],Expr::Path(msg) if msg.path.is_ident("WM_PRINT"))
                {
                    for arg in &call.args {
                        self.visit_expr(arg);
                    }
                    return;
                }
                if !changes_window(&function.ident.to_string()) {
                    self.name(&function.ident.to_string());
                }
            }
        }
        visit::visit_expr_call(self, call);
    }
    fn visit_expr_method_call(&mut self, c: &'a syn::ExprMethodCall) {
        self.name(&c.method.to_string());
        // A page receiving a literal action as its first argument deserves review regardless of
        // the controller's method name. A canvas may register that same action.
        let receiver = code(&c.receiver);
        if (self.in_state && receiver == "self" ||
            matches!(receiver.as_str(), "app" | "state" | "ui" | "view" | "self.state"))
            && c.args.first().is_some_and(|arg| {
                let arg = match arg {Expr::Call(call) => &*call.func, arg => arg};
                matches!(arg, Expr::Path(p) if p.path.segments.iter().rev().nth(1)
                    .is_some_and(|s| matches!(s.ident.to_string().as_str(), "Act" | "Op" | "Action")))
            })
        {
            self.violations.push(code(c));
        }
        visit::visit_expr_method_call(self, c);
    }
    fn visit_expr_unsafe(&mut self, block: &'a syn::ExprUnsafe) {
        if self.layout {
            self.violations.push("unsafe".into());
        }
        visit::visit_expr_unsafe(self, block);
    }
}

fn inspect(source: &str, layout: bool) -> Vec<String> {
    let file = syn::parse_file(source).unwrap();
    let mut pages = Pages::default();
    pages.visit_file(&file);
    let mut check = Boundary {
        layout,
        pages,
        in_state: false,
        violations: vec![],
    };
    check.visit_file(&file);
    check.violations
}

#[test]
fn rendering_and_geometry() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let mut errors = vec![];
    for base in DRAW.iter().chain(LAYOUTS).copied() {
        let mut paths = vec![format!("{base}.rs")];
        if root.join(base).is_dir() {
            collect(root, &root.join(base), &mut paths);
        }
        for path in paths {
            let source =
                fs::read_to_string(root.join(&path)).unwrap_or_else(|e| panic!("{path}: {e}"));
            for bad in inspect(&source, LAYOUTS.contains(&base)) {
                errors.push(format!("{path}: {bad}"));
            }
        }
    }
    assert!(
        errors.is_empty(),
        "review docs/native-ui.md:\n{}",
        errors.join("\n")
    );
}

#[test]
fn drawing_can_update_caches_but_cannot_dispatch_or_wait() {
    let allowed = r#"impl State {fn draw(&self, c: &mut Canvas){c.hit(self.id);}}
        impl Canvas {fn hit(&mut self, id: usize) {self.register(Action::Pin);}}
        impl App {fn buttons(&self,h:&mut Hits){self.button(h, Action::Tab(0));}}
        impl State {#[cfg(test)] fn prepare(&mut self){worker.send(job);}}
        #[cfg(test)] mod tests {fn fixture(){std::fs::write();}}
        #[test] fn test_save() { cfg.save() }
        fn label(){let _ = "rx.recv()"; let pending = space_storage::isolated_station(); if pending {} }"#;
    assert!(inspect(allowed, false).is_empty());
    assert!(inspect(
        "fn paint(view:&View,c:&mut Canvas){ c.hit(view.item); }",
        false
    )
    .is_empty());
    for forbidden in [
        "fn draw(){std::fs::read(p);}",
        "use std::{fs::File as F}; fn draw(){F::open(p);}",
        "use std::thread::sleep as delay; fn draw(){delay(t);}",
        "fn draw(){rx.recv_timeout(t);}",
        "fn draw(){std::future::pending();}",
        "fn draw(){space_storage::open(p);}",
        "fn draw(){settings.save();}",
        "fn draw(){super::request(query);}",
        "fn draw(){worker.send(job);}",
        "fn draw(state:&mut State){}",
        "fn paint(app:&mut App){}",
        "impl View {fn render(&mut self){}}",
        "fn icon(){space_platform::window::FileIcon::load(path);}",
        "fn paint(){queue.try_send(path);}",
        "fn layout(){app.act(Act::Ok, false);}",
        "impl State {fn page(&self){self.renamed(super::Action::Edit(9));}}",
        "fn show(app: &mut App){app.move_to(1);}",
        "impl Ui {fn draw(&mut self){self.schedule_icons();}}",
        "mod history {impl super::State {fn draw(&mut self){}}}",
        "impl State {fn draw(&self){self.run(Op::Pin);}}",
        "impl State {fn draw(&mut self){self.selected=0;}}",
    ] {
        assert!(!inspect(forbidden, false).is_empty(), "{forbidden}");
    }
    assert!(inspect("fn rows(h:i32)->i32 {h / 78}", true).is_empty());
    for forbidden in [
        "use windows_sys::Win32::Foundation::HWND as Handle;",
        "fn rows(){unsafe{measure();}}",
        "fn rows(){GetFocus();}",
        "unsafe fn rows(){measure();}",
    ] {
        assert!(!inspect(forbidden, true).is_empty(), "{forbidden}");
    }
}

#[test]
fn launcher_and_notes_share_the_read_only_contract() {
    for root in [
        "apps/space-tome/view/panel/launcher/draw",
        "apps/space-notes/draw",
        "apps/space-notes/toolbar",
    ] {
        assert!(DRAW.contains(&root));
    }
    assert!(inspect(
        "struct Painter<'a>{ state:&'a State, hits:&'a mut Hits }",
        false
    )
    .is_empty());
    for bad in [
        "struct Painter<'a>{ state:&'a mut State }",
        "struct Pager<'a>{ page:Option<&'a mut super::View<'a>> }",
        "fn render(page:&mut Screen){} use super::{State as Screen};",
        "type DocPage = App; impl DocPage { fn anything(&mut self){} }",
        "impl State { fn unknown_action(state: &mut Self){} }",
        "fn draw(page:*mut Ui) {}",
        "impl App { fn new_dispatcher(self){} }",
    ] {
        assert!(!inspect(bad, false).is_empty(), "{bad}");
    }
}

#[test]
fn window_side_effects_are_not_drawing() {
    assert!(inspect(
        "fn draw(){ SetTextColor(dc, ink); SendMessageW(edit, WM_PRINT, dc, flags); }",
        false
    )
    .is_empty());
    for bad in [
        "fn draw(){ SendMessageW(edit, WM_SETTEXT,0,txt); }",
        "fn draw(){ SendMessageW(edit, msg,0,0); }",
        "fn draw(){ SendMessageW(edit, WM_PRINT, SetFocus(h), 0); }",
        "use windows_sys::{ShowWindow as reveal}; fn f(){ reveal(); }",
        "fn draw(){ let post = PostMessageW; post(h, m, 0, 0); }",
        "fn f(){ win::MoveWindow(); }",
        "fn f(){ SetWindowPos(); }",
        "fn f(){ EnableWindow(); }",
        "fn f(){ SetWindowTextW(); }",
        "fn f(){ SetTimer(); }",
        "fn f(){ KillTimer(); }",
        "fn f(){ SetCapture(); }",
        "fn f(){ ReleaseCapture(); }",
        "fn f(){ InvalidateRect(); }",
    ] {
        for layout in [false, true] {
            assert!(!inspect(bad, layout).is_empty(), "{bad}");
        }
    }
    assert!(!inspect("fn f(){ SendMessageW(h, WM_PRINT, dc, 0); }", true).is_empty());
}
