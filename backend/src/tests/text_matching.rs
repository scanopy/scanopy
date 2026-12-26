//! Code that decides by a piece of a text breaks when someone rewords the text, and picks the wrong
//! case when two names share the piece. This reads the production source and fails on two forms:
//!
//! - `error.to_string().contains("already exists")`: an error recognized by its wording. Return a
//!   typed error and use `downcast_ref`, as `UniqueIndex` does.
//! - `match name { Some(n) if n.contains("tags") => … }` with two or more such arms: a name sorted by
//!   its pieces. Parse the whole name into an enum.
//!
//! Text from outside that offers nothing typed goes on the list in the first test, with the reason.
//!
//! It knows an error by the names in the code (`e`, `err`, `error_chain(…)`), so the output of a
//! command, text built with `format!` and a search inside a macro are left to the reader of a diff.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use syn::visit::{self, Visit};

#[test]
fn production_code_does_not_decide_by_a_piece_of_a_text() {
    let allowed = BTreeSet::from(
        [
            // reqwest reports a TLS failure as a connection failure. Only the text tells them apart.
            "daemon/discovery/integration/mod.rs From reqwest Error: from",
            // Our own text. The client should return the status code as a typed error.
            "daemon/discovery/integration/unifi/client.rs authenticate_and_verify",
            // Out of memory or file descriptors, reported by the OS through several crates.
            "daemon/discovery/types/base.rs from_error_string",
            // A connection that failed, after our own API errors were told apart by type.
            "daemon/runtime/service.rs handle_registration_error",
            // Windows has no EMFILE to compare with.
            "daemon/utils/scanner.rs check_and_handle_error",
            // Our own text. The host limit should be a typed error.
            "server/daemons/service/processing.rs process_discovery_entities",
            // hyper reports a proxy or DNS failure as a plain message.
            "installer/network.rs from_transport",
            // axum puts its own words in front of what serde says.
            "server/shared/types/api.rs FromRequest S: from_request",
            // cidr's parse error, reworded for the person who typed it.
            "server/subnets/impl/base.rs deserialize_cidr",
        ]
        .map(String::from),
    );

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeSet::new();
    for entry in walkdir::WalkDir::new(&source) {
        let entry = entry.unwrap();
        let path = entry.path().strip_prefix(&source).unwrap();
        let is_test_code = path.components().any(|part| {
            part.as_os_str()
                .to_str()
                .is_some_and(|name| name.trim_end_matches(".rs").ends_with("tests"))
        });
        if is_test_code || path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let code = std::fs::read_to_string(entry.path()).unwrap();
        for function in functions_matching_text(&code) {
            let file = path.to_str().unwrap().replace('\\', "/");
            found.insert(format!("{file} {function}"));
        }
    }

    let new: Vec<_> = found.difference(&allowed).collect();
    let fixed: Vec<_> = allowed.difference(&found).collect();
    assert!(
        new.is_empty(),
        "decides by a piece of a text, see the top of this file: {new:#?}"
    );
    assert!(
        fixed.is_empty(),
        "no longer matches text, take it off the list: {fixed:#?}"
    );
}

#[test]
fn both_forms_are_found_and_exact_checks_are_not() {
    let code = r#"
        fn wording() { if e.to_string().contains("already exists") {} }
        fn wording_in_a_variable() {
            let text = err.to_string().to_lowercase();
            if text
                .starts_with("too many") {}
        }
        fn wording_from_a_function() {
            let chain = error_chain(cause);
            if chain.contains("dns error") {}
        }
        impl From<&reqwest::Error> for Outcome {
            fn from(error: &reqwest::Error) -> Self { error.to_string().contains("tls") }
        }
        fn pieces() {
            match name {
                Some(n) if n.contains("ports") => 1,
                Some(n) if n.contains("tags") => 2,
                _ => 3,
            }
        }
        fn typed() { e.downcast_ref::<UniqueIndex>().is_some() }
        fn other_text() { lines.iter().any(|e| e.starts_with("PATH=")) }
        #[cfg(test)]
        mod tests { fn in_a_test() { err.to_string().contains("x") } }
    "#;
    assert_eq!(
        functions_matching_text(code),
        BTreeSet::from(
            [
                "wording",
                "wording_in_a_variable",
                "wording_from_a_function",
                "From reqwest Error: from",
                "pieces",
            ]
            .map(String::from)
        )
    );
}

/// The functions of `code`, outside its tests, that decide by a piece of a text. A method of a trait
/// impl comes with its trait, because one file can hold several `from`.
fn functions_matching_text(code: &str) -> BTreeSet<String> {
    let mut matches = TextMatches::default();
    matches.visit_file(&syn::parse_file(code).unwrap());
    matches.found
}

#[derive(Default)]
struct TextMatches {
    /// The names in the trait of the current impl.
    implemented_trait: Option<String>,
    function: String,
    /// Variables of the current function that hold the text of an error.
    error_texts: HashSet<String>,
    found: BTreeSet<String>,
}

impl TextMatches {
    fn in_function(&mut self, name: &syn::Ident, visit_body: impl FnOnce(&mut Self)) {
        let name = match &self.implemented_trait {
            Some(implemented) => format!("{implemented}: {name}"),
            None => name.to_string(),
        };
        let function = std::mem::replace(&mut self.function, name);
        let error_texts = std::mem::take(&mut self.error_texts);
        visit_body(self);
        self.function = function;
        self.error_texts = error_texts;
    }

    /// Whether `expr` is the text of an error: `err.to_string()`, `error_text`, `error_chain(…)`, or
    /// a variable that was set from one.
    fn is_error_text(&self, expr: &syn::Expr) -> bool {
        match expr {
            syn::Expr::MethodCall(call) => {
                let of_an_error =
                    matches!(call.method.to_string().as_str(), "to_string" | "body_text")
                        && matches!(&*call.receiver, syn::Expr::Path(path)
                    if path.path.is_ident("e") || path.path.is_ident("rejection"));
                of_an_error || self.is_error_text(&call.receiver)
            }
            syn::Expr::Call(call) => {
                let named_for_an_error = matches!(&*call.func, syn::Expr::Path(path)
                    if path.path.segments.last().is_some_and(|last| names_an_error(&last.ident)));
                named_for_an_error || call.args.iter().any(|arg| self.is_error_text(arg))
            }
            syn::Expr::Field(field) => self.is_error_text(&field.base),
            syn::Expr::Reference(reference) => self.is_error_text(&reference.expr),
            syn::Expr::Path(path) => path.path.get_ident().is_some_and(|ident| {
                self.error_texts.contains(&ident.to_string()) || names_an_error(ident)
            }),
            _ => false,
        }
    }
}

fn names_an_error(ident: &syn::Ident) -> bool {
    ident
        .to_string()
        .split('_')
        .any(|word| matches!(word, "err" | "error"))
}

/// The receiver of a `.contains("…")`, `.starts_with("…")` or `.ends_with("…")`.
fn text_searched(call: &syn::ExprMethodCall) -> Option<&syn::Expr> {
    let searches = ["contains", "starts_with", "ends_with"]
        .iter()
        .any(|method| call.method == method);
    let for_a_literal = matches!(
        call.args.first(),
        Some(syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(_),
            ..
        }))
    );
    (searches && for_a_literal).then_some(&*call.receiver)
}

/// Whether an arm's guard searches a variable the arm's pattern binds with `contains`.
fn arm_searches_its_binding(arm: &syn::Arm) -> bool {
    #[derive(Default)]
    struct Bindings(HashSet<String>);
    impl<'ast> Visit<'ast> for Bindings {
        fn visit_pat_ident(&mut self, pat: &'ast syn::PatIdent) {
            self.0.insert(pat.ident.to_string());
        }
    }
    struct Searches {
        bindings: HashSet<String>,
        found: bool,
    }
    impl<'ast> Visit<'ast> for Searches {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "contains"
                && let Some(syn::Expr::Path(path)) = text_searched(call)
                && let Some(ident) = path.path.get_ident()
            {
                self.found |= self.bindings.contains(&ident.to_string());
            }
            visit::visit_expr_method_call(self, call);
        }
    }

    let Some((_, guard)) = &arm.guard else {
        return false;
    };
    let mut bindings = Bindings::default();
    bindings.visit_pat(&arm.pat);
    let mut searches = Searches {
        bindings: bindings.0,
        found: false,
    };
    searches.visit_expr(guard);
    searches.found
}

fn is_test_item(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let last = attribute.path().segments.last();
        let marks_a_test = last.is_some_and(|segment| segment.ident == "test");
        let only_in_tests = attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<syn::Path>()
                .is_ok_and(|condition| condition.is_ident("test"));
        marks_a_test || only_in_tests
    })
}

impl<'ast> Visit<'ast> for TextMatches {
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !is_test_item(&module.attrs) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if !is_test_item(&function.attrs) {
            self.in_function(&function.sig.ident, |v| visit::visit_item_fn(v, function));
        }
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        #[derive(Default)]
        struct Names(Vec<String>);
        impl<'ast> Visit<'ast> for Names {
            fn visit_ident(&mut self, ident: &'ast syn::Ident) {
                self.0.push(ident.to_string());
            }
        }

        let implemented = item.trait_.as_ref().map(|(_, path, _)| {
            let mut names = Names::default();
            names.visit_path(path);
            names.0.join(" ")
        });
        let outer = std::mem::replace(&mut self.implemented_trait, implemented);
        visit::visit_item_impl(self, item);
        self.implemented_trait = outer;
    }

    fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
        if !is_test_item(&function.attrs) {
            self.in_function(&function.sig.ident, |v| {
                visit::visit_impl_item_fn(v, function)
            });
        }
    }

    fn visit_trait_item_fn(&mut self, function: &'ast syn::TraitItemFn) {
        self.in_function(&function.sig.ident, |v| {
            visit::visit_trait_item_fn(v, function)
        });
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let (syn::Pat::Ident(name), Some(init)) = (&local.pat, &local.init)
            && matches!(&*init.expr, syn::Expr::MethodCall(_) | syn::Expr::Call(_))
            && self.is_error_text(&init.expr)
        {
            self.error_texts.insert(name.ident.to_string());
        }
        visit::visit_local(self, local);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if text_searched(call).is_some_and(|text| self.is_error_text(text)) {
            self.found.insert(self.function.clone());
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_match(&mut self, expr: &'ast syn::ExprMatch) {
        let arms = expr.arms.iter().filter(|arm| arm_searches_its_binding(arm));
        if arms.count() > 1 {
            self.found.insert(self.function.clone());
        }
        visit::visit_expr_match(self, expr);
    }
}
