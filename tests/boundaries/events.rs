//! Inspect the parameters at registration, independently of statement order
//! and local names. Resolve only literal event lists and simple local aliases.
use super::{code, registry, test_only};
use std::collections::BTreeMap;
use syn::{
    visit::{self, Visit},
    Block, Expr, File, Item, Pat, Signature, Stmt,
};

#[derive(Default)]
struct Events {
    lists: BTreeMap<String, Vec<String>>,
    args: Vec<String>,
    range: Option<(String, String, Vec<String>)>,
    thread: Option<String>,
    checked: bool,
    seen: Vec<String>,
}

impl Events {
    fn list(&self, expr: &Expr) -> Option<Vec<String>> {
        match expr {
            Expr::Array(a) => Some(a.elems.iter().map(code).collect()),
            Expr::Reference(r) => self.list(&r.expr),
            Expr::MethodCall(c) if c.method == "into_iter" || c.method == "iter" => {
                self.list(&c.receiver)
            }
            _ => self.lists.get(&code(expr)).cloned(),
        }
    }

    fn bind(&self, pat: &Pat, expr: &Expr) -> Option<(String, String, Vec<String>)> {
        let (first, last) = match pat {
            Pat::Tuple(p) if p.elems.len() == 2 => (code(&p.elems[0]), code(&p.elems[1])),
            Pat::Ident(_) => (code(pat), code(pat)),
            Pat::Reference(p) => return self.bind(&p.pat, expr),
            _ => return None,
        };
        Some((first, last, self.list(expr)?))
    }

    fn function(&mut self, sig: &Signature, body: &Block) {
        self.args = super::parameters(sig);
        self.checked = false;
        self.thread = None;
        self.visit_block(body);
    }

    fn register(&mut self, raw: bool, args: Vec<String>) {
        let params = &self.args;
        let (first, last, callback, tid, flags) = match &args[..] {
            [a, b, module, callback, pid, tid, flags] if raw && module == "0" && pid == "0" => {
                (a, b, callback.as_str(), tid, flags.as_str())
            }
            [a, b, callback, tid] if !raw => (a, b, callback.as_str(), tid, ""),
            _ => {
                self.seen.push("invalid parameters".into());
                return;
            }
        };
        // The layout helper must forward *all four* arguments, including the
        // thread id. A constant zero would silently widen geometry monitoring.
        if raw
            && params.len() == 4
            && first == &params[0]
            && last == &params[1]
            && callback == format!("Some({})", params[2])
            && tid == &params[3]
            && flags == "WINEVENT_OUTOFCONTEXT"
        {
            self.seen.push("forward".into());
            return;
        }
        let scope = if tid == "0" {
            "global"
        } else if self.checked && self.thread.as_ref() == Some(tid) {
            "taskbar"
        } else {
            "unchecked"
        };
        let flags = if flags == "WINEVENT_OUTOFCONTEXT" || !raw {
            ""
        } else if flags == "WINEVENT_OUTOFCONTEXT|WINEVENT_SKIPOWNPROCESS" {
            " skip"
        } else if params.len() == 2 && flags == format!("WINEVENT_OUTOFCONTEXT|{}", params[1]) {
            " supplied"
        } else {
            " unexpected flags"
        };
        let record = |value: &str| format!("{scope}{flags} {callback} {value}");
        match &self.range {
            Some((a, b, events)) if a == first && b == last => {
                self.seen.extend(events.iter().map(|s| record(s)))
            }
            _ => self.seen.push(record(&format!("({first},{last})"))),
        }
    }
}

impl<'a> Visit<'a> for Events {
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if !test_only(&f.attrs) {
            self.function(&f.sig, &f.block);
        }
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        if !test_only(&f.attrs) {
            self.function(&f.sig, &f.block);
        }
    }
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        if !test_only(&m.attrs) {
            visit::visit_item_mod(self, m);
        }
    }
    fn visit_local(&mut self, local: &'a syn::Local) {
        if let (Pat::Ident(p), Some(init)) = (&local.pat, &local.init) {
            let name = p.ident.to_string();
            if let Some(list) = self.list(&init.expr) {
                self.lists.insert(name.clone(), list);
            }
            if matches!(&*init.expr, Expr::Call(call)
                if code(&call.func).ends_with("GetWindowThreadProcessId")
                && call.args.first().map(code).as_ref()==self.args.first())
            {
                self.thread = Some(name);
                self.checked = false;
            } else if self.thread.as_ref() == Some(&name) {
                self.thread = None;
            }
        }
        visit::visit_local(self, local);
    }
    fn visit_expr_if(&mut self, branch: &'a syn::ExprIf) {
        if let Some(thread) = &self.thread {
            let cond = code(&branch.cond);
            if cond == format!("{thread}!=0") {
                let old = std::mem::replace(&mut self.checked, true);
                self.visit_block(&branch.then_branch);
                self.checked = old;
                if let Some((_, other)) = &branch.else_branch {
                    self.visit_expr(other);
                }
                return;
            }
            if cond == format!("{thread}==0")
                && branch
                    .then_branch
                    .stmts
                    .iter()
                    .any(|stmt| matches!(stmt, Stmt::Expr(Expr::Return(_), _)))
            {
                self.checked = true;
            }
        }
        visit::visit_expr_if(self, branch);
    }
    fn visit_expr_for_loop(&mut self, f: &'a syn::ExprForLoop) {
        let old = self.range.take();
        self.range = self.bind(&f.pat, &f.expr);
        visit::visit_expr_for_loop(self, f);
        self.range = old;
    }
    fn visit_expr_method_call(&mut self, c: &'a syn::ExprMethodCall) {
        let old = self.range.clone();
        if c.method == "map" || c.method == "filter_map" || c.method == "for_each" {
            if let Some(Expr::Closure(f)) = c.args.first() {
                self.range = f.inputs.first().and_then(|p| self.bind(p, &c.receiver));
            }
        }
        visit::visit_expr_method_call(self, c);
        self.range = old;
    }
    fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
        if let Expr::Path(path) = &*c.func {
            let name = &path.path.segments.last().unwrap().ident;
            if name == "SetWinEventHook" || name == "hook" {
                self.register(name == "SetWinEventHook", c.args.iter().map(code).collect());
            }
        }
        visit::visit_expr_call(self, c);
    }
}

pub(super) fn check(path: &str, file: &File) -> Vec<String> {
    let mut events = Events::default();
    for item in &file.items {
        let (name, source) = match item {
            Item::Const(c) if !test_only(&c.attrs) => (c.ident.to_string(), &*c.expr),
            Item::Fn(f) if !test_only(&f.attrs) && f.sig.inputs.is_empty() => {
                let Some(Stmt::Expr(expr, None)) = f.block.stmts.last() else {
                    continue;
                };
                (format!("{}()", f.sig.ident), expr)
            }
            _ => continue,
        };
        if let Some(values) = events.list(source) {
            events.lists.insert(name, values);
        }
    }
    events.visit_file(file);
    let mut expected = registry::subscriptions(path).to_vec();
    expected.sort_unstable();
    events.seen.sort_unstable();
    if events.seen == expected {
        vec![]
    } else {
        vec![format!(
            "review event scope, flags and subscription ranges: {:?}, expected {expected:?}",
            events.seen
        )]
    }
}
