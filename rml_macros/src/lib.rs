use proc_macro::TokenStream;
use quote::quote;
use syn::parse::ParseStream;
use syn::{parse_macro_input, DeriveInput, Data, Fields};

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
        properties_mapping.insert(
            format!("__fn.{}", fn_name),
            rml_core::AbstractValue::Bool(true),
        );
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

    let generated_node_raw = generated_node.to_string();
    let _ = std::fs::write("/tmp/rml_gen_node_raw.txt", &generated_node_raw);
    let generated_node =
        inject_engine_text_based(&generated_node_raw, "engine", false, false, &functions_name);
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

    let result_str = result.to_string();
    let _ = std::fs::write("/tmp/rml_generated.txt", &result_str);
    TokenStream::from(result)
}

/// Derive `RmlModelItem` for a struct whose field names match RML property names.
///
/// Supported field types: `String`, `bool`, `f32`, `f64`, `i32`, `u32`, `i64`, `u64`,
/// `usize`, `isize`, `Color`.
/// Other types fall back to a `format!("{:?}")` string representation.
#[proc_macro_derive(RmlModelItem)]
pub fn derive_rml_model_item(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;

    let named_fields = match &input.data {
        Data::Struct(s) => match &s.fields {
            Fields::Named(f) => &f.named,
            _ => panic!("RmlModelItem only supports structs with named fields"),
        },
        _ => panic!("RmlModelItem only supports structs"),
    };

    let (writes, reads): (Vec<_>, Vec<_>) = named_fields.iter().map(|f| {
        let field = f.ident.as_ref().unwrap();
        let prop_name = field.to_string();

        let type_name = match &f.ty {
            syn::Type::Path(tp) => tp.path.segments.last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };

        let write_value = match type_name.as_str() {
            "String" => quote! { rml_core::AbstractValue::String(self.#field.clone()) },
            "bool"   => quote! { rml_core::AbstractValue::Bool(self.#field) },
            "f32"    => quote! { rml_core::AbstractValue::Number(self.#field) },
            "f64" | "i32" | "u32" | "i64" | "u64" | "usize" | "isize" =>
                quote! { rml_core::AbstractValue::Number(self.#field as f32) },
            "Color"  => quote! { rml_core::AbstractValue::Color(self.#field) },
            _ => quote! { rml_core::AbstractValue::String(format!("{:?}", self.#field)) },
        };

        let field_ty = &f.ty;
        let read_value = match type_name.as_str() {
            "String" => quote! {
                #field: engine.get_string_property_of_node(node_id, #prop_name, String::new()),
            },
            "bool" => quote! {
                #field: engine.get_bool_property_of_node(node_id, #prop_name, false),
            },
            "f32" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0),
            },
            "f64" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0) as f64,
            },
            "i32" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0) as i32,
            },
            "u32" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0) as u32,
            },
            "i64" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0) as i64,
            },
            "u64" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0) as u64,
            },
            "usize" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0) as usize,
            },
            "isize" => quote! {
                #field: engine.get_number_property_of_node(node_id, #prop_name, 0.0) as isize,
            },
            "Color" => quote! {
                #field: engine.get_color_property_of_node(
                    node_id, #prop_name,
                    macroquad::color::Color::from_rgba(0, 0, 0, 0)
                ),
            },
            _ => quote! {
                #field: <#field_ty as Default>::default(),
            },
        };

        (
            quote! { engine.set_property_of_node(node_id, #prop_name, #write_value); },
            read_value,
        )
    }).unzip();

    TokenStream::from(quote! {
        impl rml_core::RmlModelItem for #name {
            fn write_to_engine(&self, engine: &mut rml_core::RmlEngine, node_id: &str) {
                #(#writes)*
            }
            fn read_from_engine(engine: &rml_core::RmlEngine, node_id: &str) -> Self {
                Self {
                    #(#reads)*
                }
            }
        }
    })
}
