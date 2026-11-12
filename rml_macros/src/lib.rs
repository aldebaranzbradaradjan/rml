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
    // First parse
    let mut res = RmlParser::empty();
    match syn::parse::Parser::parse(
        |input: ParseStream| {
            res = RmlParser::parse_with_path(input, "".to_string(), true).unwrap();
            Ok(RmlParser::empty())
        },
        input.clone(),
    ) {
        Ok(r) => r,
        Err(_e) => RmlParser::empty(),
    };

    let (mut parsed_node, components) = (res.root_node, res.components);
    let (properties_mapping, node_hierarchy) = parsed_node.pre_generate_with_components_and_counter(&components, &mut 0);

    // Pre-transform explicit $.node.prop references in the whole input so that
    // `fn` bodies (which must be valid Rust) are parseable.  We use "" for
    // this_id / parent_id so that $.this.* and $.parent.* are left untouched
    // here and resolved later per-node during code generation.
    let input_ts2: proc_macro2::TokenStream = input.clone().into();
    let transformed_input_ts = format::transform_dollar_tokens(
        input_ts2, "", "", &properties_mapping, &node_hierarchy,
    );
    let transformed_input: TokenStream = transformed_input_ts.into();

    let res = syn::parse::Parser::parse(
        |input: ParseStream| {
            RmlParser::parse_with_path(input, "".to_string(), false)
        },
        transformed_input.clone(),
    )
    .unwrap();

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
    let generated_node = generated.1;
    let generated_functions = generated.2;
    let generated_initializer = generated.3;

    let functions_name: Vec<String> = parsed_node
        .functions
        .iter()
        .map(|f| f.sig.ident.to_string())
        .collect();

    let generated_initializer = generated_initializer.to_string();
    //let generated_initializer = format_code(&generated_initializer);
    let generated_initializer = inject_engine_text_based(
        &generated_initializer,
        "engine",
        false,
        true,
        &functions_name,
    );
    let generated_initializer = generated_initializer
        .parse::<proc_macro2::TokenStream>()
        .unwrap();

    let generated_functions = generated_functions.to_string();
    let generated_functions = format_code(&generated_functions);
    let generated_functions =
        inject_engine_text_based(&generated_functions, "engine", true, true, &functions_name);
    let generated_functions = generated_functions
        .parse::<proc_macro2::TokenStream>()
        .unwrap();

    let generated_node = generated_node.to_string();
    let generated_node =
        inject_engine_text_based(&generated_node, "engine", false, false, &functions_name);
    let generated_node = generated_node.parse::<proc_macro2::TokenStream>().unwrap();

    let result = quote! {
        {
            let mut engine = RmlEngine::new();
            #generated_node;
            #generated_functions
            #generated_initializer
            engine
        }
    };

    // let result = quote! {
    //     RmlEngine::new()
    // };

    TokenStream::from(result)
}
