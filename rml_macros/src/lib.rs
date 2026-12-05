// The code generation functions thread a lot of context through their arguments;
// they are meant to take a context struct once the pipeline is reworked (see docs/AUDIT_2026-12.md, phase 5).
#![allow(clippy::too_many_arguments)]

use proc_macro::TokenStream;
use quote::quote;
use syn::parse::ParseStream;

mod structs;
use structs::*;
mod format;
mod macros;
use format::*;

#[cfg(not(rust_analyzer))]
#[proc_macro]
pub fn rml(input: TokenStream) -> TokenStream {
    macros::reset_tracked_files();
    macros::compute_impure_fns(&input.clone().into());

    // First parse
    let mut res = RmlParser::empty();
    match syn::parse::Parser::parse(
        |input: ParseStream| {
            if let Ok(r) = RmlParser::parse_with_path(input, "".to_string(), true) { res = r; }
            Ok(RmlParser::empty())
        },
        input.clone(),
    ) {
        Ok(r) => r,
        Err(_e) => RmlParser::empty(),
    };

    let (mut parsed_node, components) = (res.root_node, res.components);
    let (mut properties_mapping, node_hierarchy) = parsed_node.pre_generate_with_components_and_counter(&components, &mut 0);

    // Scan the raw token stream for `fn <name>` patterns and add them to the
    // properties_mapping as `__fn.<name> = Bool(true)`.  We do this here because
    // in pre_parse mode functions with `$.` in their bodies fail to parse and
    // get renamed to "dummy_function", so the pre_generate pass misses them.
    fn scan_fn_names(ts: proc_macro::TokenStream) -> Vec<String> {
        let tokens: Vec<proc_macro::TokenTree> = ts.into_iter().collect();
        let mut names = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            if let proc_macro::TokenTree::Ident(id) = &tokens[i] {
                if id.to_string() == "fn" {
                    if let Some(proc_macro::TokenTree::Ident(fn_name)) = tokens.get(i + 1) {
                        names.push(fn_name.to_string());
                    }
                }
            }
            if let proc_macro::TokenTree::Group(g) = &tokens[i] {
                names.extend(scan_fn_names(g.stream()));
            }
            i += 1;
        }
        names
    }
    for fn_name in scan_fn_names(input.clone()) {
        // Only insert if not already present (pre_generate may have set Bool(false) for pure fns).
        // Fns discovered only by scan_fn_names failed to parse → they have $. → impure.
        properties_mapping
            .entry(format!("__fn.{}", fn_name))
            .or_insert(rml_core::AbstractValue::Bool(true));
    }

    // Pre-transform explicit $.node.prop references in the whole input so that
    // `fn` bodies (which must be valid Rust) are parseable.  We use "" for
    // this_id / parent_id so that $.this.* and $.parent.* are left untouched
    // here and resolved later per-node during code generation.
    let input_ts2: proc_macro2::TokenStream = input.clone().into();
    let transformed_input_ts = format::transform_dollar_tokens(
        input_ts2, "", "", &properties_mapping, &node_hierarchy,
    );
    let transformed_input: TokenStream = transformed_input_ts.into();
    let res = match syn::parse::Parser::parse(
        |input: ParseStream| {
            RmlParser::parse_with_path(input, "".to_string(), false)
        },
        transformed_input.clone(),
    ) {
        Ok(r) => r,
        Err(e) => return TokenStream::from(e.to_compile_error()),
    };

    let (mut parsed_node, components) = (res.root_node, res.components);

    let generated = parsed_node.generate_with_components_and_counter(
        &components,
        &mut 0,
        &properties_mapping,
        &node_hierarchy,
        "",
        false,
        false,
    );
    let generated_node = generated.node;
    let generated_functions = generated.fns;
    let generated_initializer = generated.init;

    let functions_name: Vec<String> = parsed_node
        .functions
        .iter()
        .filter(|f| macros::fn_needs_engine(f))
        .map(|f| f.sig.ident.to_string())
        .collect();

    let generated_initializer = inject_engine_calls_ts(generated_initializer, &functions_name);
    let generated_functions = inject_engine_calls_ts(generated_functions, &functions_name);
    let generated_node = inject_engine_calls_ts(generated_node, &functions_name);

    // Make cargo rebuild this crate when one of the component files changes.
    let tracked_files: Vec<String> = macros::take_tracked_files()
        .into_iter()
        .filter_map(|p| p.to_str().map(str::to_string))
        .collect();

    let result = quote! {
        {
            #( const _: &[u8] = include_bytes!(#tracked_files); )*
            let mut __rml_engine = RmlEngine::new();
            {
                // Generated code always sees `engine` as `&mut RmlEngine`, as in callbacks,
                // so that RML fns taking `engine` can be called from any context.
                let engine: &mut RmlEngine = &mut __rml_engine;
                #generated_node;
                #generated_functions
                #generated_initializer
            }
            __rml_engine
        }
    };

    TokenStream::from(result)
}

