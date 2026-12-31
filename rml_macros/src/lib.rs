// The `$` transform functions thread a lot of context through their arguments.
#![allow(clippy::too_many_arguments)]

//! The `rml!` macro. The pipeline:
//! 1. [`parse`]: the input is parsed once; what may use the `$` syntax (property blocks and
//!    expressions, function bodies) is kept as tokens.
//! 2. [`expand`]: the components are expanded once, on the syntax tree, into a tree of
//!    built-in nodes with their final ids; the types of the properties are computed from it.
//! 3. [`codegen`]: the code that builds the engine; the `$` expressions are resolved per
//!    node ([`format`]).

use proc_macro::TokenStream;
use quote::quote;

mod codegen;
mod expand;
mod format;
mod i18n;
mod parse;
mod structs;
use structs::*;

#[cfg(not(rust_analyzer))]
#[proc_macro]
pub fn rml(input: TokenStream) -> TokenStream {
    expand_rml(input.into())
        .unwrap_or_else(|e| {
            // Still an engine: the code using it type-checks, no cascade of errors.
            let error = e.to_compile_error();
            quote! { { #error; RmlEngine::new() } }
        })
        .into()
}

fn expand_rml(input: proc_macro2::TokenStream) -> syn::Result<proc_macro2::TokenStream> {
    parse::reset_tracked_files();
    let parsed: RmlParser = syn::parse2(i18n::translate_calls(input)?)?;
    let mut expander = expand::Expander::default();
    let mut tree = expander.expand_root(parsed)?;
    expand::check_loaders(&mut tree)?;
    expand::check_unique_ids(&tree)?;
    expand::check_props(&tree)?;
    let impure = expand::impure_fns(&tree);
    let (mut properties_mapping, node_hierarchy) = expand::type_map(&tree, &impure);
    // The id written for the nodes that got another (`p_status` → `status`), for `$.p.status`.
    for (id, local) in expander.locals {
        properties_mapping.insert(format!("__local.{id}"), AbstractValue::String(local));
    }
    // The nodes of the component instances by their name in the component (`b1_icon` →
    // `icon`), for the paths through an instance (`$.b1.icon`).
    for (id, local) in expander.component_locals {
        properties_mapping.insert(format!("__clocal.{id}"), AbstractValue::String(local));
    }

    // The nodes of a Repeater's delegate (one per item): `__in_delegate.{id}` is the nearest
    // Repeater around them.
    fn mark_delegates(node: &ENode, repeater: Option<&str>, pm: &mut std::collections::HashMap<String, AbstractValue>) {
        if let Some(r) = repeater {
            pm.insert(format!("__in_delegate.{}", node.id), AbstractValue::String(r.to_string()));
        }
        let inner = if node.kind == rml_types::ItemTypeEnum::Repeater { Some(node.id.as_str()) } else { repeater };
        for child in &node.children {
            mark_delegates(child, inner, pm);
        }
    }
    mark_delegates(&tree, None, &mut properties_mapping);

    let generated = codegen::generate(&tree, &properties_mapping, &node_hierarchy, &impure, "", false, false, 0);
    let generated = NodeCode {
        node: format::strip_id_markers(generated.node),
        fns: format::strip_id_markers(generated.fns),
        init: format::strip_id_markers(generated.init),
        ..generated
    };

    // A `$.node.prop` left unresolved: unknown node or property, or a property without type.
    let declared = expand::declared_props(&tree);
    let mut errors: Vec<syn::Error> = Vec::new();
    for code in [&generated.node, &generated.fns, &generated.init] {
        format::unresolved_dollars(code, &properties_mapping, &node_hierarchy, &declared, &mut errors);
    }
    let mut errors = errors.into_iter();
    if let Some(mut error) = errors.next() {
        error.extend(errors);
        return Err(error);
    }

    // Calls by bare name to the functions of the input that need `engine` get it.
    let functions_name: Vec<String> = tree
        .functions
        .iter()
        .filter(|sf| sf.global)
        .map(|sf| sf.f.name.to_string())
        .filter(|name| impure.contains(name))
        .collect();
    let generated_initializer = format::inject_engine_calls_ts(generated.init, &functions_name);
    let generated_functions = format::inject_engine_calls_ts(generated.fns, &functions_name);
    let generated_node = format::inject_engine_calls_ts(generated.node, &functions_name);

    // Make cargo rebuild this crate when one of the component files changes.
    let tracked_files: Vec<String> = parse::take_tracked_files()
        .into_iter()
        .filter_map(|p| p.to_str().map(str::to_string))
        .collect();

    Ok(quote! {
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
    })
}
