//! `tr("Bonjour {name}", name: $.user.text)` in RML code: the text in the current language
//! (`RmlEngine::tr`).

use proc_macro2::{Delimiter, Group, Ident, Spacing, Span, TokenStream, TokenTree};
use quote::{quote, quote_spanned};
use syn::LitStr;

/// Replace the calls to `tr` by calls to the engine's. Before any other transformation: the
/// arguments may use the `$` syntax, and what calls `tr` needs `engine`.
pub fn translate_calls(ts: TokenStream) -> syn::Result<TokenStream> {
    let tokens: Vec<TokenTree> = ts.into_iter().collect();
    let mut out = TokenStream::new();
    let mut i = 0;
    while i < tokens.len() {
        match (&tokens[i], tokens.get(i + 1)) {
            (TokenTree::Ident(name), Some(TokenTree::Group(args)))
                if name == "tr" && args.delimiter() == Delimiter::Parenthesis && is_free_call(&tokens[..i]) =>
            {
                out.extend(translate_call(name.span(), args.stream())?);
                i += 2;
                continue;
            }
            (TokenTree::Group(g), _) => {
                let mut group = Group::new(g.delimiter(), translate_calls(g.stream())?);
                group.set_span(g.span());
                out.extend([TokenTree::Group(group)]);
            }
            (other, _) => out.extend([other.clone()]),
        }
        i += 1;
    }
    Ok(out)
}

/// Whether the name after `before` is called by itself: not `x.tr()`, `m::tr()`, `fn tr()`.
fn is_free_call(before: &[TokenTree]) -> bool {
    match before {
        [.., TokenTree::Ident(i)] if i == "fn" => false,
        [.., TokenTree::Punct(p)] if p.as_char() == '.' => false,
        [.., TokenTree::Punct(a), TokenTree::Punct(b)] if a.as_char() == ':' && b.as_char() == ':' => a.spacing() != Spacing::Joint,
        _ => true,
    }
}

fn translate_call(span: Span, args: TokenStream) -> syn::Result<TokenStream> {
    let tokens: Vec<TokenTree> = args.into_iter().collect();
    let mut parts = tokens.split(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ','));
    let text: TokenStream = parts.next().unwrap_or_default().iter().cloned().collect();
    let text: LitStr = syn::parse2(text)
        .map_err(|_| syn::Error::new(span, "`tr` takes a text written in place: `tr(\"Bonjour {name}\", name: …)`; for another one, `engine.tr(&text, &[])`"))?;
    let (mut names, mut lets, mut values) = (Vec::new(), Vec::new(), Vec::new());
    let mut context = None;
    for part in parts.filter(|part| !part.is_empty()) {
        // `name: value`, or `name` for the variable of this name.
        let (name, value) = match part {
            [TokenTree::Ident(name)] => (name, quote! { #name }),
            [TokenTree::Ident(name), TokenTree::Punct(colon), value @ ..]
                if colon.as_char() == ':' && colon.spacing() == Spacing::Alone && !value.is_empty() =>
            {
                (name, translate_calls(value.iter().cloned().collect())?)
            }
            _ => return Err(syn::Error::new(part[0].span(), "an argument of `tr` is written `name: value`")),
        };
        // Written in place too: `rml_tr` finds it in the code.
        if name == "context" {
            context = Some(syn::parse2::<LitStr>(value).map_err(|_| {
                syn::Error::new(name.span(), "the `context` of `tr` is a string written in place: `context: \"menu\"`")
            })?);
            continue;
        }
        if !text.value().contains(&format!("{{{name}}}")) {
            return Err(syn::Error::new(name.span(), format!("the text has no `{{{name}}}`")));
        }
        // A `let` each: a value may borrow `engine` itself.
        let variable = Ident::new(&format!("__rml_tr_{name}"), Span::call_site());
        lets.push(quote_spanned! { name.span() => let #variable = (#value).to_string(); });
        names.push(name.to_string());
        values.push(variable);
    }
    let args = quote! { &[ #((#names, #values.as_str())),* ] };
    let call = match context {
        Some(context) => quote! { engine.tr_in(#context, #text, #args) },
        None => quote! { engine.tr(#text, #args) },
    };
    Ok(if names.is_empty() { call } else { quote! { ({ #(#lets)* #call }) } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn translated(src: &str) -> Result<String, String> {
        translate_calls(src.parse().unwrap()).map(|ts| ts.to_string().replace(' ', "")).map_err(|e| e.to_string())
    }

    #[test]
    fn calls_become_the_engines() {
        assert_eq!(translated("text: tr(\"a b\") x: 1").unwrap(), "text:engine.tr(\"ab\",&[])x:1");
        let out = translated("{ f(tr(\"{n} {who}\", n: $.a.b + 1.0, who)) }").unwrap();
        assert!(out.contains("let__rml_tr_n=($.a.b+1.0).to_string();let__rml_tr_who=(who).to_string();"), "{out}");
        assert!(out.contains("engine.tr(\"{n}{who}\",&[(\"n\",__rml_tr_n.as_str()),(\"who\",__rml_tr_who.as_str())])"), "{out}");
        for other in ["engine.tr(a)", "m::tr(a)", "fn tr(a: f32) {}"] {
            assert_eq!(translated(other).unwrap(), other.replace(' ', ""));
        }
    }

    #[test]
    fn a_context_is_passed_apart() {
        assert_eq!(translated("tr(\"a\", context: \"b\")").unwrap(), "engine.tr_in(\"b\",\"a\",&[])");
        let out = translated("tr(\"{x}\", context: \"b\", x)").unwrap();
        assert!(out.contains("engine.tr_in(\"b\",\"{x}\",&[(\"x\",__rml_tr_x.as_str())])"), "{out}");
        assert!(translated("tr(\"a\", context: b)").unwrap_err().contains("written in place"));
    }

    #[test]
    fn a_wrong_call_is_an_error() {
        assert!(translated("tr(text)").unwrap_err().contains("written in place"));
        assert!(translated("tr(\"a\", n: 1)").unwrap_err().contains("no `{n}`"));
        assert!(translated("tr(\"{n}\", 1)").unwrap_err().contains("`name: value`"));
    }
}
