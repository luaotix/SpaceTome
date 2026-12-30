//! Source-level contracts for production entry points. No macro expansion or
//! name resolution. Use the isolated app tests for actual teardown and timing.
use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use std::{collections::BTreeMap, fs, path::Path};
use syn::{
    visit::{self, Visit},
    Attribute, Expr, File,
};

mod events;
mod examples;
mod native_ui;
mod registry;
mod themes;

// Keep syntax, ignore comments, formatting, trailing commas and quoted examples.
fn code(value: &impl ToTokens) -> String {
    fn tokens(input: TokenStream, out: &mut String) {
        use proc_macro2::Delimiter::*;
        for token in input {
            match token {
                TokenTree::Group(g) => {
                    let (open, close) = match g.delimiter() {
                        Parenthesis => ("(", ")"),
                        Brace => ("{", "}"),
                        Bracket => ("[", "]"),
                        None => ("", ""),
                    };
                    out.push_str(open);
                    tokens(g.stream(), out);
                    out.push_str(close);
                }
                TokenTree::Literal(l) if l.to_string().contains(['"', '\'']) => out.push('#'),
                t => out.push_str(&t.to_string()),
            }
        }
        if out.ends_with(',') {
            out.pop();
        }
    }
    let mut out = String::new();
    tokens(value.to_token_stream(), &mut out);
    out
}

const REQUIRE_FORBID: &[&str] = &[
    "crates/core/lib.rs",
    "crates/theme/lib.rs",
    "crates/monitor-core/lib.rs",
    "crates/protocol/lib.rs",
    "crates/storage/lib.rs",
    "crates/layout-core/model.rs",
];

fn forbidden(file: &File) -> bool {
    file.attrs.iter().any(|a| {
        a.path().is_ident("forbid")
            && a.parse_args_with(
                syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated,
            )
            .is_ok_and(|names| names.iter().any(|n| n.is_ident("unsafe_code")))
    })
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().segments.last().is_some_and(|s| s.ident == "test") || code(&a.meta) == "cfg(test)"
    })
}

fn parameters(sig: &syn::Signature) -> Vec<String> {
    sig.inputs
        .iter()
        .filter_map(|arg| match arg {
            syn::FnArg::Typed(p) => match &*p.pat {
                syn::Pat::Ident(id) => Some(id.ident.to_string()),
                other => Some(code(other)),
            },
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct Function {
    name: String,
    body: String,
    hooks: usize,
    helpers: usize,
    threads: usize,
    repeats: bool,
    blocking: Vec<String>,
    bindings: BTreeMap<String, String>,
    branches: Vec<(String, String)>,
    params: Vec<String>,
    loops: Vec<String>,
}

// Reject a new receive loop even if the original one-shot call is still there.
// A bounded scan (e.g. 0..60) does not keep a thread alive indefinitely.
#[derive(Default)]
struct Repeats(bool);

impl<'ast> Visit<'ast> for Repeats {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        self.0 |= match expr {
            Expr::Loop(_) | Expr::While(_) => true,
            Expr::ForLoop(f) => !finite(&f.expr),
            Expr::MethodCall(c) => waits(&c.method.to_string()),
            Expr::Call(c) => matches!(&*c.func, Expr::Path(path)
                if waits(&path.path.segments.last().unwrap().ident.to_string())),
            _ => false,
        };
        visit::visit_expr(self, expr);
    }
}

fn finite(expr: &Expr) -> bool {
    match expr {
        Expr::Array(_) => true,
        Expr::Range(r) => matches!(r.end.as_deref(), Some(Expr::Lit(_))),
        Expr::Try(t) => finite(&t.expr),
        Expr::Reference(r) => finite(&r.expr),
        Expr::MethodCall(c) if c.method == "context" => finite(&c.receiver),
        Expr::MethodCall(c) => c.method == "as_object" || c.method == "as_array",
        _ => false,
    }
}

fn waits(name: &str) -> bool {
    matches!(
        name,
        "recv"
            | "recv_timeout"
            | "blocking_recv"
            | "blocking_recv_many"
            | "wait"
            | "wait_while"
            | "park"
            | "park_timeout"
            | "block_on"
            | "pending"
            | "WaitForSingleObject"
            | "WaitForMultipleObjects"
            | "WaitForSingleObjectEx"
            | "WaitForMultipleObjectsEx"
            | "GetMessageW"
    )
}

impl Function {
    fn blocking(&mut self, body: Option<&Expr>) {
        let mut repeats = Repeats::default();
        if let Some(expr) = body {
            repeats.visit_expr(expr);
        }
        // Keep each task separate. A short operation beside a long-lived wait
        // must not authorize the other closure.
        self.blocking.push(match body {
            Some(Expr::Closure(c)) if !repeats.0 => code(&c.body),
            _ => String::new(),
        });
    }

    fn thread(&mut self, body: Option<&Expr>) {
        self.threads += 1;
        if let Some(expr) = body {
            let mut repeats = Repeats::default();
            repeats.visit_expr(expr);
            self.repeats |= repeats.0;
        }
    }
}

#[derive(Default)]
struct Scan {
    file: String,
    current: Function,
    functions: Vec<Function>,
    problems: Vec<String>,
}

impl Scan {
    fn function(&mut self, attrs: &[Attribute], sig: &syn::Signature, body: &syn::Block) {
        if test_only(attrs) {
            return;
        }
        let parent = std::mem::take(&mut self.current);
        self.current.name = sig.ident.to_string();
        self.current.params = parameters(sig);
        self.visit_block(body);
        self.current.body = code(body);
        self.functions
            .push(std::mem::replace(&mut self.current, parent));
    }
}

impl<'ast> Visit<'ast> for Scan {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.function(&f.attrs, &f.sig, &f.block);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.function(&f.attrs, &f.sig, &f.block);
    }
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !test_only(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }
    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let (syn::Pat::Ident(p), Some(init)) = (&local.pat, &local.init) {
            self.current
                .bindings
                .insert(p.ident.to_string(), code(&init.expr));
        }
        visit::visit_local(self, local);
    }
    fn visit_expr_while(&mut self, expr: &'ast syn::ExprWhile) {
        self.current.loops.push(code(&expr.cond));
        visit::visit_expr_while(self, expr);
    }
    fn visit_expr_if(&mut self, branch: &'ast syn::ExprIf) {
        self.current
            .branches
            .push((code(&branch.cond), code(&branch.then_branch)));
        visit::visit_expr_if(self, branch);
    }
    fn visit_use_rename(&mut self, item: &'ast syn::UseRename) {
        if matches!(
            item.ident.to_string().as_str(),
            "SetWinEventHook"
                | "SetForegroundWindow"
                | "AllowSetForegroundWindow"
                | "CreateThread"
                | "spawn"
                | "spawn_blocking"
                | "block_in_place"
        ) {
            self.problems.push(format!(
                "keep the registration name visible: {}",
                code(item)
            ));
        }
    }
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(target) = &*call.func {
            let path = code(target);
            let name = target.path.segments.last().unwrap().ident.to_string();
            match name.as_str() {
                "SetWinEventHook" => self.current.hooks += 1,
                "SetForegroundWindow" | "AllowSetForegroundWindow" => {
                    // The hidden menu owner and the user's chosen external
                    // layout target are not SpaceTome window reveals.
                    // These three test modules are gated by the parent file.
                    let permitted = matches!(
                        self.file.as_str(),
                        "apps/space-notes/snippets.rs"
                            | "apps/space-notes/snippets/startup.rs"
                            | "apps/space-tome/view/panel/launcher/fixture.rs"
                    ) || self.file == "crates/platform/activation.rs"
                        || (name == "SetForegroundWindow"
                            && matches!(
                                (self.file.as_str(), self.current.name.as_str()),
                                ("apps/space-tome/frame.rs", "track")
                                    | ("crates/layout-core/native.rs", "activate")
                            ));
                    if !permitted {
                        self.problems.push(format!(
                            "{}: use space_platform::activation",
                            self.current.name
                        ));
                    }
                }
                "spawn_blocking" | "block_in_place" => self.current.blocking(call.args.last()),
                "hook" if self.file == registry::POSITION => self.current.helpers += 1,
                "CreateThread"
                | "CreateRemoteThread"
                | "_beginthread"
                | "_beginthreadex"
                | "spawn_unchecked"
                | "spawn_scoped"
                | "spawn_scoped_unchecked" => self.current.thread(call.args.last()),
                // Distinguish the registered wrappers and a local process launcher.
                "spawn" => match (self.file.as_str(), path.as_str()) {
                    (_, "tokio::spawn" | "tokio::task::spawn")
                    | ("apps/space-data/words/bridge.rs", "Worker::spawn")
                    | ("crates/monitor-win/hardware/sampler.rs", "Self::spawn")
                    | ("apps/space-tome/host/launch.rs", "spawn") => {}
                    _ => self.current.thread(call.args.last()),
                },
                _ => {}
            }
            for arg in &call.args {
                self.visit_expr(arg);
            }
        } else {
            visit::visit_expr_call(self, call);
        }
    }
    fn visit_expr_path(&mut self, expr: &'ast syn::ExprPath) {
        // A raw function pointer can otherwise bypass the call visitor.
        let path = code(expr);
        if matches!(
            expr.path
                .segments
                .last()
                .unwrap()
                .ident
                .to_string()
                .as_str(),
            "SetWinEventHook"
                | "SetForegroundWindow"
                | "AllowSetForegroundWindow"
                | "spawn_blocking"
                | "block_in_place"
        ) || path.ends_with("thread::spawn")
            || self.file == registry::POSITION && path == "hook"
        {
            self.problems
                .push(format!("avoid indirect registration: {}", code(expr)));
        }
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let tokens = code(&mac.tokens);
        if [
            "SetWinEventHook(",
            "SetForegroundWindow(",
            "AllowSetForegroundWindow(",
            "thread::spawn(",
            "spawn_blocking",
            "block_in_place",
            "thread::Builder::",
            "CreateThread(",
        ]
        .iter()
        .any(|name| tokens.contains(name))
        {
            self.problems
                .push("keep registrations out of opaque macro input".into());
        }
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "spawn_blocking" || call.method == "block_in_place" {
            self.current.blocking(call.args.last());
        }
        // Command::spawn has no argument. Tokio tasks are not OS worker threads.
        if !call.args.is_empty()
            && matches!(
                call.method.to_string().as_str(),
                "spawn" | "spawn_scoped" | "spawn_unchecked" | "spawn_scoped_unchecked"
            )
            && !matches!(call.args.first(), Some(Expr::Async(_)))
        {
            self.current.thread(call.args.last());
        }
        visit::visit_expr_method_call(self, call);
    }
}

// A named function can occur in several impl blocks in the same file.
// Only match the one that actually creates the worker or registers the event.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    Hook,
    Layout,
    Worker,
    Short,
    Blocking,
    Guard,
}
type Rule = (&'static str, &'static str, Kind, &'static [&'static str]);

fn check_file(path: &str, file: &File, rules: &[Rule]) -> Vec<String> {
    let mut scan = Scan {
        file: path.to_owned(),
        ..Scan::default()
    };
    if !test_only(&file.attrs) {
        scan.visit_file(file);
    }
    scan.functions.push(scan.current);
    let mut errors = scan.problems;
    if REQUIRE_FORBID.contains(&path) && !forbidden(file) {
        errors.push("require unconditional #![forbid(unsafe_code)]".into());
    }
    if registry::safe_module(path) && has_unsafe(file.to_token_stream()) {
        errors.push("unsafe code outside a registered native module".into());
    }
    if rules
        .iter()
        .any(|r| matches!(r.2, Kind::Hook | Kind::Layout))
    {
        errors.extend(events::check(path, file));
    }
    for f in &scan.functions {
        if !f.blocking.is_empty() && !rules.iter().any(|r| r.2 == Kind::Blocking && r.1 == f.name) {
            errors.push(format!("{}: unregistered blocking task", f.name));
        }
        for (calls, kind, count) in [
            (f.hooks, Kind::Hook, 1),
            (f.helpers, Kind::Layout, registry::LAYOUT_CALLS),
            (f.threads, Kind::Worker, 1),
        ] {
            if calls == 0 {
                continue;
            }
            let declared = rules.iter().any(|(_, name, mode, _)| {
                *name == f.name && (*mode == kind || (kind == Kind::Worker && *mode == Kind::Short))
            });
            if !declared || calls != count {
                errors.push(format!(
                    "{}: unregistered or repeated {kind:?} ({calls})",
                    f.name
                ));
            }
        }
    }
    for &(_, name, kind, expected) in rules {
        let matches: Vec<_> = scan
            .functions
            .iter()
            .filter(|f| {
                f.name == name
                    && match kind {
                        Kind::Blocking => !f.blocking.is_empty(),
                        Kind::Hook => f.hooks != 0,
                        Kind::Layout => f.helpers != 0,
                        Kind::Worker | Kind::Short => f.threads != 0,
                        Kind::Guard => expected
                            .iter()
                            .all(|part| f.body.contains(&part.replace([' ', '\n'], ""))),
                    }
            })
            .collect();
        if matches.len() != 1 {
            errors.push(format!("{name}: expected one {kind:?} with {expected:?}"));
            continue;
        }
        let f = matches[0];
        if kind == Kind::Blocking {
            if f.blocking.len() != expected.len()
                || f.blocking
                    .iter()
                    .any(|job| expected.iter().filter(|op| job.contains(**op)).count() != 1)
                || expected
                    .iter()
                    .any(|op| f.blocking.iter().filter(|job| job.contains(*op)).count() != 1)
            {
                errors.push(format!("{name}: review blocking task count, operation and lifetime, expected {expected:?}"));
            }
            continue;
        }
        if !registry::guards(path, name, f, &scan.functions) {
            errors.push(format!(
                "{name}: changed subscription, enable or shutdown condition"
            ));
        }
        for part in expected {
            if !f.body.contains(&part.replace([' ', '\n'], "")) {
                errors.push(format!("{name}: {kind:?} changed, expected {part}"));
            }
        }
        if kind == Kind::Short && f.repeats {
            errors.push(format!("{name}: review lifetime of one-shot job"));
        }
    }
    errors
        .into_iter()
        .map(|msg| format!("{path}::{msg}"))
        .collect()
}

// Scan tokens, including unsafe functions, impls, traits, externs and macro
// inputs. Comments and string literals never appear as keyword identifiers.
fn has_unsafe(stream: TokenStream) -> bool {
    stream.into_iter().any(|token| match token {
        TokenTree::Group(group) => has_unsafe(group.stream()),
        TokenTree::Ident(ident) => ident == "unsafe",
        _ => false,
    })
}

fn collect(root: &Path, dir: &Path, paths: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(root, &path, paths);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            paths.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/"),
            );
        }
    }
}

#[test]
fn production_boundaries() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let mut rules: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for rule in registry::RULES {
        rules.entry(rule.0).or_default().push(*rule);
    }
    let mut paths = vec![];
    for dir in ["apps", "crates"] {
        collect(root, &root.join(dir), &mut paths);
    }
    let mut errors = vec![];
    for path in paths {
        let source = fs::read_to_string(root.join(&path)).unwrap();
        let rules = rules.remove(path.as_str()).unwrap_or_default();
        if !REQUIRE_FORBID.contains(&path.as_str())
            && !(registry::safe_module(&path) && source.contains("unsafe"))
            && rules.is_empty()
            && ![
                "spawn",
                "block_in_place",
                "SetWinEventHook",
                "SetForegroundWindow",
                "AllowSetForegroundWindow",
                "CreateThread",
                "CreateRemoteThread",
                "_beginthread",
            ]
            .iter()
            .any(|token| source.contains(token))
        {
            continue;
        }
        let file = syn::parse_file(&source).unwrap_or_else(|e| panic!("{path}: {e}"));
        if let Some((_, owner, module)) = registry::TEST_MODULES
            .iter()
            .find(|(file, ..)| *file == path)
        {
            let owner = syn::parse_file(&fs::read_to_string(root.join(owner)).unwrap()).unwrap();
            assert!(
                owner.items.iter().any(|i| matches!(i, syn::Item::Mod(m)
                if m.ident == *module && test_only(&m.attrs))),
                "no longer test-only: {path}"
            );
            continue;
        }
        errors.extend(check_file(&path, &file, &rules));
    }
    assert!(
        rules.is_empty(),
        "missing registered modules: {:?}",
        rules.keys()
    );
    assert!(
        errors.is_empty(),
        "review tests/boundaries/registry.rs:\n{}",
        errors.join("\n")
    );
}
