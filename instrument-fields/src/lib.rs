#![feature(rustc_private)]
#![warn(unused_extern_crates)]

extern crate rustc_ast;
extern crate rustc_errors;
extern crate rustc_span;

use core::ops::ControlFlow;
use rustc_ast::ast::{
    AssocItem, AssocItemKind, AttrArgs, AttrItemKind, AttrKind, Attribute, Block, Expr, ExprKind,
    Fn, Item, ItemKind, PatKind,
};
use rustc_ast::token::TokenKind;
use rustc_ast::tokenstream::{TokenStream, TokenTree};
use rustc_ast::visit::{self, Visitor};
use rustc_errors::DiagDecorator;
use rustc_lint::{EarlyContext, EarlyLintPass, LintContext};

dylint_linting::declare_pre_expansion_lint! {
    /// Detects bare identifiers in `#[instrument(fields(x))]` where `x` is a
    /// function parameter, or where `x` is never recorded in the function body.
    ///
    /// With `skip_all`, a bare param name silently creates a
    /// `tracing::field::Empty` span field instead of capturing the parameter.
    /// Without `skip_all`, it shadows the auto-captured parameter with Empty.
    /// A bare non-parameter name that is never recorded via
    /// `Span::current().record()` is permanently Empty and likely a mistake.
    pub BARE_INSTRUMENT_FIELDS,
    Warn,
    "bare parameter names in `#[instrument(fields(...))]` create Empty span fields"
}

impl EarlyLintPass for BareInstrumentFields {
    fn check_item(&mut self, cx: &EarlyContext<'_>, item: &Item) {
        let ItemKind::Fn(fn_item) = &item.kind else { return };
        check_fn_attrs(cx, &item.attrs, fn_item);
    }

    fn check_impl_item(&mut self, cx: &EarlyContext<'_>, item: &AssocItem) {
        let AssocItemKind::Fn(fn_item) = &item.kind else { return };
        check_fn_attrs(cx, &item.attrs, fn_item);
    }

    fn check_trait_item(&mut self, cx: &EarlyContext<'_>, item: &AssocItem) {
        let AssocItemKind::Fn(fn_item) = &item.kind else { return };
        check_fn_attrs(cx, &item.attrs, fn_item);
    }
}

/// Collects all bound identifier names from function parameters, recursing
/// into destructuring patterns like `Path(bundle_id): Path<String>`.
fn param_names(fn_item: &Fn) -> Vec<&str> {
    let mut names = Vec::new();
    for param in &fn_item.sig.decl.inputs {
        collect_pat_idents(&param.pat.kind, &mut names);
    }
    names
}

fn collect_pat_idents<'a>(pat: &'a PatKind, names: &mut Vec<&'a str>) {
    match pat {
        PatKind::Ident(_, ident, sub) => {
            names.push(ident.name.as_str());
            if let Some(sub_pat) = sub {
                collect_pat_idents(&sub_pat.kind, names);
            }
        }
        PatKind::TupleStruct(_, _, pats) | PatKind::Tuple(pats) => {
            for inner in pats {
                collect_pat_idents(&inner.kind, names);
            }
        }
        PatKind::Struct(_, _, fields, _) => {
            for field in fields {
                collect_pat_idents(&field.pat.kind, names);
            }
        }
        PatKind::Or(pats) => {
            for inner in pats {
                collect_pat_idents(&inner.kind, names);
            }
        }
        PatKind::Ref(inner, _, _) | PatKind::Paren(inner) => {
            collect_pat_idents(&inner.kind, names);
        }
        _ => {}
    }
}

fn check_fn_attrs(cx: &EarlyContext<'_>, attrs: &[Attribute], fn_item: &Fn) {
    let params = param_names(fn_item);
    for attr in attrs {
        if is_instrument_attr(attr) {
            check_instrument_fields(cx, attr, &params, fn_item.body.as_deref());
        }
    }
}

/// Returns `true` if the attribute is `#[instrument(...)]` or
/// `#[tracing::instrument(...)]`.
fn is_instrument_attr(attr: &Attribute) -> bool {
    let AttrKind::Normal(normal) = &attr.kind else { return false };
    let segments: Vec<&str> = normal
        .item
        .path
        .segments
        .iter()
        .map(|seg| seg.ident.name.as_str())
        .collect();
    matches!(&segments[..], ["instrument"] | ["tracing", "instrument"])
}

/// Walks the attribute token stream to find `fields(...)` and flags bare
/// parameter names inside it.
fn check_instrument_fields(
    cx: &EarlyContext<'_>,
    attr: &Attribute,
    params: &[&str],
    body: Option<&Block>,
) {
    let AttrKind::Normal(normal) = &attr.kind else { return };
    let AttrItemKind::Unparsed(AttrArgs::Delimited(delim_args)) = &normal.item.args else {
        return;
    };

    let tokens: Vec<_> = delim_args.tokens.iter().collect();
    let has_skip_all = has_ident_token(&tokens, "skip_all");

    for window in tokens.windows(2) {
        let is_fields_ident = matches!(
            window[0],
            TokenTree::Token(token, _) if token.kind == TokenKind::Ident(
                rustc_span::Symbol::intern("fields"),
                rustc_ast::token::IdentIsRaw::No,
            )
        );
        if !is_fields_ident {
            continue;
        }
        if let TokenTree::Delimited(_, _, rustc_ast::token::Delimiter::Parenthesis, inner) =
            window[1]
        {
            check_fields_tokens(cx, inner, params, has_skip_all, body);
        }
    }
}

/// Returns `true` if the top-level token stream contains a bare identifier with
/// the given name (not inside a delimited group).
fn has_ident_token(tokens: &[&TokenTree], name: &str) -> bool {
    tokens.iter().any(|tree| {
        matches!(
            tree,
            TokenTree::Token(tok, _)
                if tok.kind == TokenKind::Ident(
                    rustc_span::Symbol::intern(name),
                    rustc_ast::token::IdentIsRaw::No,
                )
        )
    })
}

/// Collects bare identifiers from inside `fields(...)` with their spans.
fn collect_bare_fields(tokens: &TokenStream) -> Vec<(rustc_span::Symbol, rustc_span::Span)> {
    let trees: Vec<_> = tokens.iter().collect();
    let mut bare_fields = Vec::new();
    let mut idx = 0;
    while idx < trees.len() {
        // `%ident` or `?ident` are format-hinted captures (Display/Debug).
        if matches!(
            &trees[idx],
            TokenTree::Token(tok, _)
                if tok.kind == TokenKind::Percent
                    || tok.kind == TokenKind::Question
        ) {
            idx = skip_to_next_comma(&trees, idx + 1);
            continue;
        }

        let TokenTree::Token(token, _) = &trees[idx] else {
            idx += 1;
            continue;
        };
        let TokenKind::Ident(sym, _) = token.kind else {
            idx += 1;
            continue;
        };

        let next_kind = trees.get(idx + 1).and_then(|tree| match tree {
            TokenTree::Token(tok, _) => Some(&tok.kind),
            _ => None,
        });

        match next_kind {
            Some(TokenKind::Eq | TokenKind::PathSep) => {
                idx = skip_to_next_comma(&trees, idx + 2);
            }
            _ => {
                bare_fields.push((sym, token.span));
                idx += 1;
                if matches!(
                    trees.get(idx),
                    Some(TokenTree::Token(tok, _)) if tok.kind == TokenKind::Comma
                ) {
                    idx += 1;
                }
            }
        }
    }
    bare_fields
}

/// Inspects the tokens inside `fields(...)` and warns on bare identifiers that
/// match a function parameter name, or that are never recorded in the body.
fn check_fields_tokens(
    cx: &EarlyContext<'_>,
    tokens: &TokenStream,
    params: &[&str],
    has_skip_all: bool,
    body: Option<&Block>,
) {
    let bare_fields = collect_bare_fields(tokens);

    // Collect bare field names that match params, for computing the skip list.
    let bare_param_names: Vec<&str> = bare_fields
        .iter()
        .filter_map(|(sym, _)| {
            let name = sym.as_str();
            params.contains(&name).then_some(name)
        })
        .collect();

    // Build the `skip(...)` suggestion: all params NOT in the bare fields list.
    let skip_params: Vec<&str> = params
        .iter()
        .filter(|param| !bare_param_names.contains(param))
        .copied()
        .collect();

    for (sym, span) in &bare_fields {
        let name = sym.as_str();
        if body_records_field(body, name) {
            continue;
        }
        if params.contains(&name) {
            emit_param_warning(cx, *span, name, has_skip_all, &skip_params);
        } else {
            emit_unrecorded_warning(cx, *span, name);
        }
    }
}

fn emit_param_warning(
    cx: &EarlyContext<'_>,
    span: rustc_span::Span,
    name: &str,
    has_skip_all: bool,
    skip_params: &[&str],
) {
    cx.opt_span_lint(
        BARE_INSTRUMENT_FIELDS,
        Some(span),
        DiagDecorator(|diag| {
            if has_skip_all {
                let skip_suggestion = format!("skip({})", skip_params.join(", "));
                diag.primary_message(format!(
                    "bare field `{name}` in `#[instrument]` creates an Empty span field \
                     instead of capturing the parameter"
                ));
                diag.help(if skip_params.is_empty() {
                    format!(
                        "remove `skip_all` so `#[instrument]` captures `{name}` \
                         automatically, or use `{name} = {name}` to capture it explicitly"
                    )
                } else {
                    format!(
                        "use `{skip_suggestion}` instead of `skip_all` so `#[instrument]` \
                         captures `{name}` automatically, or use `{name} = {name}` to \
                         capture it explicitly"
                    )
                });
            } else {
                diag.primary_message(format!(
                    "bare field `{name}` in `#[instrument]` shadows the auto-captured \
                     parameter with an Empty value"
                ));
                diag.help(format!(
                    "remove `{name}` from `fields()` to use the auto-captured value, \
                     or rename the field to avoid shadowing"
                ));
            }
        }),
    );
}

fn emit_unrecorded_warning(cx: &EarlyContext<'_>, span: rustc_span::Span, name: &str) {
    cx.opt_span_lint(
        BARE_INSTRUMENT_FIELDS,
        Some(span),
        DiagDecorator(|diag| {
            diag.primary_message(format!(
                "bare field `{name}` in `#[instrument]` is permanently Empty"
            ));
            diag.help(format!(
                "`{name}` is not a parameter and is never recorded via \
                 `Span::current().record()` in the function body. Either remove it, \
                 assign a value with `{name} = <expr>`, or record it inside the function"
            ));
        }),
    );
}

/// Checks whether the function body contains a `.record("field_name", ...)`
/// method call, indicating the field is set via `Span::current().record()`.
fn body_records_field(body: Option<&Block>, field_name: &str) -> bool {
    let Some(body) = body else { return false };
    let mut finder = RecordCallFinder { target: field_name };
    matches!(finder.visit_block(body), ControlFlow::Break(()))
}

/// AST visitor that short-circuits when it finds a `.record("target", ...)`
/// method call where the first argument is a string literal matching the
/// target field name.
struct RecordCallFinder<'a> {
    target: &'a str,
}

impl<'ast> Visitor<'ast> for RecordCallFinder<'_> {
    type Result = ControlFlow<()>;

    fn visit_expr(&mut self, expr: &'ast Expr) -> Self::Result {
        if let ExprKind::MethodCall(call) = &expr.kind {
            if call.seg.ident.name.as_str() == "record" {
                if let Some(first_arg) = call.args.first() {
                    if let ExprKind::Lit(lit) = &first_arg.kind {
                        if matches!(
                            lit.kind,
                            rustc_ast::token::LitKind::Str
                                | rustc_ast::token::LitKind::StrRaw(_)
                        ) && lit.symbol.as_str() == self.target
                        {
                            return ControlFlow::Break(());
                        }
                    }
                }
            }
        }
        visit::walk_expr(self, expr)
    }
}

/// Advance past value-expression tokens until we hit a `,` or end-of-stream.
/// Returns the index of the token *after* the comma (or the stream length).
fn skip_to_next_comma(trees: &[&TokenTree], start: usize) -> usize {
    let mut idx = start;
    while idx < trees.len() {
        if matches!(
            &trees[idx],
            TokenTree::Token(tok, _) if tok.kind == TokenKind::Comma
        ) {
            return idx + 1;
        }
        idx += 1;
    }
    idx
}

#[cfg(test)]
mod tests {
    #[test]
    fn ui() {
        dylint_testing::ui_test(env!("CARGO_PKG_NAME"), "ui");
    }
}