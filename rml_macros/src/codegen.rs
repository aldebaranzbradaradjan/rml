//! Code generation from the expanded tree ([`ENode`]).

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use rml_types::ItemTypeEnum;
use std::collections::{HashMap, HashSet};

use crate::expand::ids_under;
use crate::format::*;
use crate::structs::*;

/// Returns true if `ts` still contains unresolved `$` Punct tokens at any depth.
/// An unresolved `$` means a `$.node.prop` expression that couldn't be expanded
/// (e.g. inside a Repeater whose item ids are only known at runtime). We skip
/// syntax validation in that case to avoid false-positive "expected an expression"
/// errors — rustc will catch the real issue with its own message.
/// The color of a block `Color::new(r, g, b, a)` of four number literals (a color string
/// given at compile time, see `parse::color_value`): a constant, not a binding.
fn constant_color(ts: &TokenStream) -> Option<[f32; 4]> {
    let syn::Expr::Call(call) = syn::parse2::<syn::Expr>(ts.clone()).ok()? else {
        return None;
    };
    let syn::Expr::Path(path) = &*call.func else {
        return None;
    };
    let names: Vec<String> = path.path.segments.iter().map(|s| s.ident.to_string()).collect();
    if names != ["Color", "new"] || call.args.len() != 4 {
        return None;
    }
    let mut rgba = [0.0; 4];
    for (c, arg) in rgba.iter_mut().zip(&call.args) {
        *c = match arg {
            syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Float(f), .. }) => f.base10_parse().ok()?,
            syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Int(i), .. }) => i.base10_parse().ok()?,
            _ => return None,
        };
    }
    Some(rgba)
}

/// A property value known at compile time, as a `PropLiteral` (`add_literal_props`).
fn literal_tokens(value: &AbstractValue) -> TokenStream {
    match value {
        AbstractValue::Null => quote! { ::rml_core::PropLiteral::Null },
        AbstractValue::Number(n) => quote! { ::rml_core::PropLiteral::Number(#n) },
        AbstractValue::Bool(b) => quote! { ::rml_core::PropLiteral::Bool(#b) },
        AbstractValue::String(s) => quote! { ::rml_core::PropLiteral::Str(#s) },
        AbstractValue::Color([r, g, b, a]) => quote! { ::rml_core::PropLiteral::Color([#r, #g, #b, #a]) },
    }
}

fn contains_dollar(ts: &proc_macro2::TokenStream) -> bool {
    for tt in ts.clone().into_iter() {
        match tt {
            proc_macro2::TokenTree::Punct(ref p) if p.as_char() == '$' => return true,
            proc_macro2::TokenTree::Group(ref g) if contains_dollar(&g.stream()) => return true,
            _ => {}
        }
    }
    false
}

/// Syntax-check a resolved block by parsing it with syn.
/// Returns `Some(compile_error! ts)` if the block has a syntax error.
/// `context` is used to annotate the error with the node/property name so the
/// user can find the block even when the span still shows the macro invocation.
/// Skips validation when unresolved `$` tokens remain (Repeater context or
/// unknown property — rustc will report those itself).
fn check_block_syntax(block_ts: &proc_macro2::TokenStream, context: &str) -> Option<proc_macro2::TokenStream> {
    if contains_dollar(block_ts) {
        return None;
    }
    let plain = strip_id_markers(block_ts.clone());
    let wrapped = quote! { { #plain } };
    if let Err(e) = syn::parse2::<syn::Block>(wrapped) {
        let msg = format!("{} — in rml block: {}", e, context);
        Some(syn::Error::new(e.span(), msg).to_compile_error())
    } else {
        None
    }
}

/// Applies `transform_dollar_tokens` to a block unless we are inside a Repeater
/// (where ids are only known at runtime and transformation is deferred).
fn resolve_block(
    oblock: proc_macro2::TokenStream,
    parent_is_repeater: bool,
    id: &str,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
) -> proc_macro2::TokenStream {
    if !parent_is_repeater {
        transform_dollar_tokens(oblock, id, parent_id, pm, nh)
    } else {
        oblock
    }
}

/// Wraps a callback body + binding call.
/// Inside a Repeater (`ancestor_is_repeater`) the Arc<str> `new_id` must be
/// re-cloned around any `move` closure so it doesn't get consumed early.
fn gen_callback_binding(
    block_ts: proc_macro2::TokenStream,
    binding: proc_macro2::TokenStream,
    ancestor_is_repeater: bool,
    context: &str,
) -> proc_macro2::TokenStream {
    if let Some(err) = check_block_syntax(&block_ts, context) {
        return err;
    }
    if ancestor_is_repeater {
        quote! {
            {
                let new_id_b = new_id.clone();
                let new_id = new_id.clone();
                let cb_id = engine.add_callback(move |engine| { #block_ts });
                let new_id = new_id_b.clone();
                #binding
            }
        }
    } else {
        quote! {
            {
                let cb_id = engine.add_callback(move |engine| { #block_ts });
                #binding
            }
        }
    }
}

fn gen_repeater_functions(
    id: &str,
    depth: usize,
    child: &NodeCode,
    properties: &[(PropertyType, PropertyKey, Value)],
    properties_mapping: &HashMap<String, AbstractValue>,
    node_hierarchy: &[(String, Vec<String>)],
) -> (String, Vec<proc_macro2::TokenStream>) {
    let r_child_node_id = child.id.clone();
    let child_temp_var = format_ident!("temp_node_{}", r_child_node_id);
    let r_child_node = quote! { #child_temp_var };
    let r_child_functions = child.fns.clone();

    let mut pm = properties_mapping.clone();
    pm.insert(format!("{}.index", r_child_node_id), AbstractValue::Number(0.0));

    let r_child_initializer = transform_dollar_tokens(child.init.clone(), &r_child_node_id, id, &pm, node_hierarchy);
    let r_child_code     = transform_dollar_tokens(child.node.clone(), &r_child_node_id, id, &pm, node_hierarchy);

    // Each item gets its own ids: those of the delegate's nodes, suffixed by the item's.
    let mut per_item = Vec::new();
    collect_children(node_hierarchy, id, &mut per_item);
    let r_child_code = diversify_ids(r_child_code, &per_item, depth);
    let r_child_initializer = diversify_ids(r_child_initializer, &per_item, depth);
    // The functions of the delegate: those of a Repeater nested in it use its ids too.
    let r_child_functions = diversify_ids(r_child_functions, &per_item, depth);

    let create_fn_name     = format_ident!("{}_create_item", id);
    let delete_fn_name     = format_ident!("{}_delete_item", id);
    let delete_all_fn_name = format_ident!("{}_delete_all",  id);
    let (create_in, delete_in) = repeater_item_fns(id);

    let model_field_props_code: proc_macro2::TokenStream = {
        let r_child_node_var = format_ident!("temp_node_{}", r_child_node_id);
        let creators: Vec<proc_macro2::TokenStream> = properties.iter().filter_map(|(_, k, v)| {
            if let PropertyKey::Composed { base, field } = k {
                if base == "model" {
                    let field_str = field.to_string();
                    let default_av = match v.to_string().as_str() {
                        "string" => quote! { AbstractValue::String(String::new()) },
                        "bool"   => quote! { AbstractValue::Bool(false) },
                        "number" => quote! { AbstractValue::Number(0.0) },
                        "color"  => quote! { AbstractValue::Color(::macroquad::color::WHITE) },
                        _ => return None,
                    };
                    return Some(quote! {
                        engine.create_property(#r_child_node_var, #field_str, #default_av);
                    });
                }
            }
            None
        }).collect();
        quote! { #(#creators)* }
    };

    // `prefix`: the suffix of the item of the Repeater around this one ("" without any). The
    // Repeater is then `{id}_{prefix}`, its items `{child}_{prefix}_{index}`.
    let create_fn = quote! {
        fn #create_in(engine: &mut RmlEngine, prefix: &str, index: u32) -> u32 {
            let new_id: ::std::sync::Arc<str> = ::std::sync::Arc::from(::rml_core::item_chain(prefix, index));
            let repeater_id = if prefix.is_empty() { #id.to_string() } else { format!("{}_{}", #id, prefix) };
            let Some(repeater_node) = engine.get_node_id(&repeater_id) else {
                return 0;
            };

            #r_child_functions
            #r_child_code;
            engine.add_child(repeater_node, #r_child_node);
            let prop = engine.add_property(Property::new(AbstractValue::Number(index as f32)));
            engine.add_property_to_node(#r_child_node, "index", prop);
            // `row` holds the actual data-model row currently displayed in this slot.
            // virtual_list_scroll updates it via set_property_of_node, which requires the
            // property to already exist on the node.
            let prop_row = engine.add_property(Property::new(AbstractValue::Number(index as f32)));
            engine.add_property_to_node(#r_child_node, "row", prop_row);
            #model_field_props_code

            #r_child_initializer

            0
        }
        /// Create item `index` of the Repeater (one in no other Repeater).
        #[allow(dead_code)]
        fn #create_fn_name(engine: &mut RmlEngine, index: u32) -> u32 {
            #create_in(engine, "", index)
        }
    };

    let delete_fn = quote! {
        fn #delete_in(engine: &mut RmlEngine, prefix: &str, index: u32) {
            let item_id = format!("{}_{}", #r_child_node_id, ::rml_core::item_chain(prefix, index));
            if let Some(node_id) = engine.get_node_id(&item_id) {
                engine.remove_node(node_id);
            }
        }
        /// Remove item `index` of the Repeater (one in no other Repeater).
        #[allow(dead_code)]
        fn #delete_fn_name(engine: &mut RmlEngine, index: u32) {
            #delete_in(engine, "", index)
        }
    };

    let delete_all_fn = quote! {
        fn #delete_all_fn_name(engine: &mut RmlEngine) {
            // The actual children: item keys are not `0..count` once items were removed.
            let items = engine.get_children_str_ids_by_id(#id).unwrap_or_default();
            for item_id in items.iter().rev() {
                if let Some(node_id) = engine.get_node_id(item_id) {
                    engine.remove_node(node_id);
                }
            }
        }
    };

    (r_child_node_id, vec![create_fn, delete_fn, delete_all_fn])
}

/// The functions creating and removing an item of Repeater `id`, given the suffix of the
/// item around it (see `RmlEngine::model_attach`).
fn repeater_item_fns(id: &str) -> (proc_macro2::Ident, proc_macro2::Ident) {
    (format_ident!("__rml_{}_create", id), format_ident!("__rml_{}_delete", id))
}

/// A Loader's functions and its initialization: `__rml_load_{id}` creates its child with its
/// bindings, then runs `on_loaded`; `__rml_unload_{id}` removes it. They follow `active`.
fn gen_loader(
    node: &ENode,
    children: &[NodeCode],
    parent_id: &str,
    properties_mapping: &HashMap<String, AbstractValue>,
    node_hierarchy: &[(String, Vec<String>)],
) -> (TokenStream, TokenStream) {
    // One child: checked by the expansion.
    let Some(child) = children.first() else {
        return (quote! {}, quote! {});
    };
    let (id, page_id) = (&node.id, &child.id);
    let (page_code, page_init) = (&child.node, &child.init);
    let page = format_ident!("temp_node_{}", page_id);
    let load = format_ident!("__rml_load_{}", id);
    let unload = format_ident!("__rml_unload_{}", id);
    let on_loaded = node.properties.iter().filter(|(_, k, _)| k.to_string() == "on_loaded").map(|(_, _, v)| match v {
        Value::Block(block) => {
            let block = resolve_block(block.clone(), false, id, parent_id, properties_mapping, node_hierarchy);
            check_block_syntax(&block, &format!("on_loaded in node '{id}'")).unwrap_or(quote! { { #block } })
        }
        _ => quote! {},
    });
    let fns = quote! {
        fn #load(engine: &mut RmlEngine) {
            let Some(loader) = engine.get_node_id(#id) else { return };
            if engine.get_node_id(#page_id).is_some() {
                return;
            }
            #page_code
            engine.add_child(loader, #page);
            #page_init
            engine.set_loaded(#id, true);
            #(#on_loaded)*
        }
        fn #unload(engine: &mut RmlEngine) {
            if let Some(page) = engine.get_node_id(#page_id) {
                engine.remove_node(page);
                engine.set_loaded(#id, false);
            }
        }
    };
    let ids = ids_under(node);
    let init = quote! {
        engine.register_loader(#id, &[ #(#ids),* ]);
        {
            let cb_id = engine.add_callback(move |engine| {
                if engine.get_bool_property_of_node(#id, "active", true) { #load(engine) } else { #unload(engine) }
            });
            engine.bind_node_property_to_callback(#id, "active", cb_id);
        }
        if engine.get_bool_property_of_node(#id, "active", true) {
            #load(engine);
        }
    };
    (fns, init)
}

/// `source`, `filter` and `sort` of a ProxyModel: made into its initialization.
fn is_proxy_rule(k: &PropertyKey) -> bool {
    matches!(k, PropertyKey::Simple(ident) if ident == "source" || ident == "filter" || ident == "sort")
}

/// A ProxyModel's initialization: attached as a model named after it, `filter` and `sort`
/// made functions of the row of the source they test (`$.id.model.role` reads it).
fn gen_proxy(
    node: &ENode,
    parent_id: &str,
    pm: &HashMap<String, AbstractValue>,
    nh: &[(String, Vec<String>)],
) -> TokenStream {
    let id = &node.id;
    let Some(source) = crate::expand::proxy_source(&node.properties) else {
        let msg = format!("the ProxyModel '{id}' shows a model: `source: model_name`");
        return syn::Error::new(node.span, msg).to_compile_error();
    };
    let rule = |name: &str, ty: TokenStream, wrap: fn(TokenStream) -> TokenStream| -> TokenStream {
        let value = node.properties.iter().find(|(_, k, _)| matches!(k, PropertyKey::Simple(i) if i == name));
        let block = match value {
            Some((_, _, Value::Block(block))) => block.clone(),
            Some((_, _, Value::Lit(lit))) => quote! { #lit },
            Some((_, _, Value::Ident(ident))) => quote! { #ident },
            None => return quote! { None },
        };
        let rows = crate::format::proxy_rows(block, id, &source, pm);
        let code = transform_dollar_tokens(rows, id, parent_id, pm, nh);
        let ctx = format!("`{name}` of the ProxyModel '{id}'");
        if let Some(err) = check_block_syntax(&code, &ctx) {
            return err;
        }
        let body = wrap(code);
        quote! {
            Some({
                #[allow(unused_variables)]
                fn rule(engine: &mut RmlEngine, __rml_proxy_row: usize) -> #ty { #body }
                rule
            })
        }
    };
    let filter = rule("filter", quote! { bool }, |code| quote! { { #code } });
    let sort = rule("sort", quote! { ::rml_core::SortKey }, |code| {
        quote! { ::rml_core::IntoSortKey::into_sort_key({ #code }) }
    });
    let id_tok = NodeId(id);
    quote! {
        engine.attach_proxy_rml(#id_tok, #source, #filter, #sort);
    }
}

/// A ThreadRunner's functions and its initialization: `{id}_start` runs `run` in a thread
/// (its `$` expressions resolved for a thread: see `format::transform_thread_tokens`),
/// `{id}_cancel` cancels it; `on_done` and `on_error` are given to the engine.
fn gen_thread_runner(
    node: &ENode,
    parent_id: &str,
    properties_mapping: &HashMap<String, AbstractValue>,
    node_hierarchy: &[(String, Vec<String>)],
) -> (TokenStream, TokenStream) {
    let id = &node.id;
    let start = format_ident!("{}_start", id);
    let cancel = format_ident!("{}_cancel", id);
    let run = node.properties.iter().find(|(_, k, _)| k.to_string() == "run").map(|(_, _, v)| v);
    let body = match run {
        Some(Value::Block(block)) => block.clone(),
        Some(_) => {
            let msg = format!("`run` of the ThreadRunner '{id}' is a block: `run: {{ … Ok(()) }}`");
            return (syn::Error::new(node.span, msg).to_compile_error(), quote! {});
        }
        None => quote! { Ok(()) },
    };
    let thread = match transform_thread_tokens(body, id, parent_id, properties_mapping, node_hierarchy) {
        Ok(resolved) => resolved,
        Err(e) => return (e.to_compile_error(), quote! {}),
    };
    let body = thread.code;
    let mut shared: Vec<TokenStream> = thread
        .props
        .iter()
        .map(|(node_id, prop)| {
            let var = shared_var(node_id, prop);
            let node_tok = NodeId(node_id);
            quote! { let #var = engine.shared_prop(#node_tok, #prop); }
        })
        .collect();
    shared.extend(thread.models.iter().map(|model| {
        let var = shared_model_var(model);
        quote! { let #var = engine.shared_model(#model); }
    }));
    let fns = quote! {
        fn #start(engine: &mut RmlEngine) {
            let Some(__rml_started) = engine.thread_start(#id) else { return };
            #(#shared)*
            engine.thread_spawn(__rml_started, move |__rml_job: &ThreadJob| -> ThreadResult { #body });
        }
        fn #cancel(engine: &mut RmlEngine) {
            engine.thread_cancel(#id);
        }
    };
    let handler = |name: &str| -> TokenStream {
        let block = node.properties.iter().find(|(_, k, _)| k.to_string() == name).and_then(|(_, _, v)| match v {
            Value::Block(b) => Some(b.clone()),
            _ => None,
        });
        match block {
            Some(block) => {
                let block = transform_dollar_tokens(block, id, parent_id, properties_mapping, node_hierarchy);
                let context = format!("{name} in node '{id}'");
                if let Some(err) = check_block_syntax(&block, &context) {
                    return err;
                }
                quote! {
                    Some(engine.add_callback(move |engine| {
                        #[allow(unused_variables)]
                        let error = engine.get_string_property_of_node(#id, "error", String::new());
                        { #block }
                    }))
                }
            }
            None => quote! { None },
        }
    };
    let (on_done, on_error) = (handler("on_done"), handler("on_error"));
    let init = quote! {
        {
            let __rml_done = #on_done;
            let __rml_error = #on_error;
            engine.thread_handlers(#id, __rml_done, __rml_error);
        }
    };
    (fns, init)
}

/// The code of `node` and its subtree: node creation (`node`), functions (`fns`), and
/// bindings and `on_ready` blocks (`init`).
pub fn generate(
    node: &ENode,
    properties_mapping: &HashMap<String, AbstractValue>,
    node_hierarchy: &[(String, Vec<String>)],
    impure: &HashSet<String>,
    parent_id: &str,
    parent_is_repeater: bool,
    ancestor_is_repeater: bool,
    repeater_depth: usize,
) -> NodeCode {
    let node_type_str = node.type_name.as_str();
    let node_type = node.kind;
    let id = node.id.clone();
    let temp_node = format_ident!("temp_node_{}", id);

    let child_results: Vec<NodeCode> = node
        .children
        .iter()
        .map(|child| generate(
            child,
            properties_mapping,
            node_hierarchy,
            impure,
            &id,
            node_type == ItemTypeEnum::Repeater,
            ancestor_is_repeater || parent_is_repeater || node_type == ItemTypeEnum::Repeater,
            repeater_depth + usize::from(node_type == ItemTypeEnum::Repeater),
        ))
        .collect();

    let initializer_of_childs: Vec<proc_macro2::TokenStream>;
    let child_code: Vec<proc_macro2::TokenStream>;
    let child_temp_nodes: Vec<proc_macro2::TokenStream>;
    let child_functions: Vec<proc_macro2::TokenStream>;
    let repeater_child_functions: Vec<proc_macro2::TokenStream>;
    // Template root id for the Repeater (first child id), used in model_attach.
    let mut repeater_template_root_id: String = String::new();

    // The page of a Loader is created by a function, not with the tree.
    let mut loader_init = quote! {};
    if node_type == ItemTypeEnum::Loader {
        let (fns, init) = gen_loader(node, &child_results, parent_id, properties_mapping, node_hierarchy);
        repeater_child_functions = vec![fns];
        loader_init = init;
        child_temp_nodes = Vec::new();
        child_code = Vec::new();
        child_functions = child_results.iter().map(|nc| nc.fns.clone()).collect();
        initializer_of_childs = Vec::new();
    }
    else if node_type != ItemTypeEnum::Repeater {
        repeater_child_functions = Vec::new();

        child_temp_nodes = child_results
            .iter()
            .map(|nc| {
                let child_temp_var = format_ident!("temp_node_{}", nc.id);
                quote! { #child_temp_var }
            })
            .collect();

        child_code = child_results.iter().map(|nc| nc.node.clone()).collect();
        child_functions = child_results.iter().map(|nc| nc.fns.clone()).collect();
        initializer_of_childs = child_results.iter().map(|nc| nc.init.clone()).collect();
    }
    else {
        initializer_of_childs = Vec::new();
        child_code = Vec::new();
        child_temp_nodes = Vec::new();
        child_functions = Vec::new();

        // One child: checked by the expansion.
        let Some(delegate) = child_results.first() else {
            return NodeCode { id, node: quote! {}, fns: quote! {}, init: quote! {} };
        };
        let (template_root_id, fns) = gen_repeater_functions(
            &id,
            repeater_depth + 1,
            delegate,
            &node.properties,
            properties_mapping,
            node_hierarchy,
        );
        repeater_template_root_id = template_root_id;
        repeater_child_functions = fns;
    }

    // Property bindings (reactive expressions): run before children so children
    // can reference parent properties.
    let initializer_props: Vec<proc_macro2::TokenStream> = node
        .properties
        .iter()
        .map(|(_t, k, v)| {
            let k_string = k.to_string();
            if let (PropertyKey::Animate(property), Value::Block(block)) = (k, v) {
                let block_ts = resolve_block(block.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                let name = property.to_string();
                return check_block_syntax(&block_ts, &format!("`{k_string}` in node '{id}'")).unwrap_or(quote! {
                    {
                        let (duration, easing): (f32, Easing) = { #block_ts };
                        engine.animate_property(#temp_node, #name, duration, easing);
                    }
                });
            }
            let k_ident = k.to_ident();
            if node_type == ItemTypeEnum::ThreadRunner && k_string == "run" || matches!(k, PropertyKey::Mutex(_)) {
                return quote! {};
            }
            if node_type == ItemTypeEnum::ProxyModel && is_proxy_rule(k) {
                return quote! {};
            }

            if !k_string.starts_with("on_") && !k_string.ends_with("_changed") {
                let value = match v {
                    Value::Block(oblock) if constant_color(oblock).is_some() => quote! {},
                    Value::Block(oblock) => {
                        let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);

                        let ctx = format!("property '{}' in node '{}'", k_string, id);
                        if let Some(err) = check_block_syntax(&block_ts, &ctx) {
                            return err;
                        }

                        // The engine evaluates the binding now, records what it reads, and
                        // evaluates it again when one of those changes.
                        let temp_node_copy = temp_node.clone();
                        let bind = quote! {
                            engine.bind_property(#temp_node_copy, stringify!(#k_ident), move |engine: &mut RmlEngine| -> AbstractValue {
                                { #block_ts }.into()
                            });
                        };
                        if ancestor_is_repeater {
                            // The closure takes a clone: `new_id` stays available after it.
                            quote! {
                                {
                                    let new_id = new_id.clone();
                                    #bind
                                }
                            }
                        } else {
                            bind
                        }
                    }
                    _ => { quote! {} }
                };
                value
            }
            else {
                quote! {}
            }
        }).collect();

    // on_ready blocks: run AFTER children and auto_repeater_init so children
    // (including Repeater instances) are fully created when on_ready executes.
    let initializer_ready: Vec<proc_macro2::TokenStream> = node
        .properties
        .iter()
        .filter_map(|(_t, k, v)| {
            let k_string = k.to_string();
            if !k_string.starts_with("on_ready") {
                return None;
            }
            match v {
                Value::Block(oblock) => {
                    let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                    let ctx = format!("on_ready in node '{}'", id);
                    if let Some(err) = check_block_syntax(&block_ts, &ctx) {
                        return Some(err);
                    }
                    // `engine` is already a `&mut RmlEngine` in the generated code.
                    Some(quote! { { #block_ts } })
                }
                _ => None,
            }
        }).collect();

    // For Repeater nodes: auto-wire the model and optionally create items from item_count.
    //
    // The model name defaults to the Repeater's own id. Add `model: "other_name"` to
    // the Repeater properties to share a model across multiple Repeaters:
    //   Repeater { id: list_a  model: "shared"  Row { id: row_a … } }
    //   Repeater { id: list_b  model: "shared"  Row { id: row_b … } }
    // Then $.shared.append(item) updates both views.
    let auto_repeater_init = if node_type == ItemTypeEnum::Repeater
        && !node.properties.iter().any(|(_, k, _)| k.to_string().starts_with("on_ready"))
    {
        // Extract optional `model: "name"` or `model: name` property; default to repeater id.
        let model_name: String = node.properties.iter().find_map(|(_t, k, v)| {
            if k.to_string() == "model" {
                match v {
                    Value::Lit(syn::Lit::Str(s)) => Some(s.value()),
                    Value::Ident(ident) => Some(ident.to_string()),
                    _ => None,
                }
            } else { None }
        }).unwrap_or_else(|| id.clone());

        let (repeater_create_fn, repeater_delete_fn) = repeater_item_fns(&id);
        // The suffix of the item around the Repeater, in a delegate.
        let prefix = if repeater_depth > 0 { quote! { &*new_id } } else { quote! { "" } };
        let tmpl_root = repeater_template_root_id.as_str();

        // Collect model.X role names declared in this Repeater.
        let role_names: Vec<proc_macro2::TokenStream> = node.properties.iter().filter_map(|(_, k, _)| {
            if let PropertyKey::Composed { base, field } = k {
                if base == "model" {
                    let s = field.to_string();
                    return Some(quote! { #s });
                }
            }
            None
        }).collect();

        let id_tok = NodeId(&id);
        let tmpl_root_tok = NodeId(tmpl_root);
        // The model is named after the Repeater by default: per item, in a delegate.
        let model_name_tok = if model_name == id { quote! { #id_tok } } else { quote! { #model_name } };
        // Only a Repeater given an `item_count` follows it: one without fills its model
        // (named after it) with `engine.model_push`, `attach_table_model`…
        let has_count = node.properties.iter().any(|(_, k, _)| k.to_string() == "item_count");
        quote! {
            // If the Repeater has an explicit `model_name` prop set at init time, use it.
            // This lets a component forward a caller-supplied model name via a reactive binding.
            {
                let _mn = engine.get_string_property_of_node(#id_tok, "model_name", #model_name_tok.to_string());
                let _mn = if _mn.is_empty() { #model_name_tok.to_string() } else { _mn };
                // Collect declared model.X role names for notify support.
                let _roles: &[&str] = &[ #(#role_names),* ];
                engine.model_attach(&_mn, #id_tok, #tmpl_root_tok, #prefix, #repeater_create_fn, #repeater_delete_fn, _roles);
                // Without a model of its own, the items follow `item_count` (a model of so
                // many rows, named after the Repeater); with one, `item_count` items are
                // added once.
                let _rid = (#id_tok).to_string();
                if #has_count && _mn == _rid {
                    engine.repeater_follow_count(&_rid, &_mn);
                } else {
                    let _r_count = engine.get_number_property_of_node(#id_tok, "item_count", 0.0) as u32;
                    for _r_i in 0 .. _r_count {
                        #repeater_create_fn(engine, #prefix, _r_i);
                    }
                }
            }
        }
    } else {
        quote! {}
    };

    let (thread_fns, thread_init) = if node_type == ItemTypeEnum::ThreadRunner {
        if ancestor_is_repeater || parent_is_repeater {
            let msg = format!("the ThreadRunner '{id}' is in the delegate of a Repeater (or of a ListView, a TableView): not supported");
            (syn::Error::new(node.span, msg).to_compile_error(), quote! {})
        } else {
            gen_thread_runner(node, parent_id, properties_mapping, node_hierarchy)
        }
    } else {
        (quote! {}, quote! {})
    };

    let proxy_init = if node_type != ItemTypeEnum::ProxyModel {
        quote! {}
    } else if ancestor_is_repeater || parent_is_repeater {
        let msg = format!("the ProxyModel '{id}' is in the delegate of a Repeater (or of a ListView, a TableView): not supported");
        syn::Error::new(node.span, msg).to_compile_error()
    } else {
        gen_proxy(node, parent_id, properties_mapping, node_hierarchy)
    };

    // Order: property bindings → children → Repeater item creation → on_ready.
    // on_ready runs last so all children (including Repeater instances) exist.
    let initializer_code = quote! {
        #(#initializer_props)*
        #(#initializer_of_childs)*
        #auto_repeater_init
        #loader_init
        #thread_init
        #proxy_init
        #(#initializer_ready)*
    };

    let functions: Vec<proc_macro2::TokenStream> = node
        .functions
        .iter()
        .map(|sf| gen_fn(sf, properties_mapping, node_hierarchy, impure))
        .collect();

    let functions_code = quote! {
        #thread_fns
        #(#functions)*
        #(#child_functions)*
        #(#repeater_child_functions)*
    };

    // Generate the properties code
    // We need to check if the property is a block with initializer, a callback or a value
    // The properties known at compile time, created by one call from a table.
    let mut literals: Vec<TokenStream> = Vec::new();
    let properties: Vec<proc_macro2::TokenStream> = node
        .properties
        .iter()
        .filter(|(_, k, _)| !matches!(k, PropertyKey::Animate(_) | PropertyKey::Mutex(_)))
        .filter(|(_, k, _)| {
            // Generated by `gen_thread_runner`.
            let name = k.to_string();
            node_type != ItemTypeEnum::ThreadRunner || !matches!(name.as_str(), "run" | "on_done" | "on_error")
        })
        // Generated by `gen_proxy`.
        .filter(|(_, k, _)| node_type != ItemTypeEnum::ProxyModel || !is_proxy_rule(k))
        .map(|(_t, k, v)| {
            let k_string = k.to_string();
            let k_ident = k.to_ident();

            // Skip meta model declarations (model: name, model.field: type) for
            // Repeater-style annotations (PropertyType::Unknown). Do NOT skip typed
            // property declarations like `string model: ""` on a component root.
            // Match the key's structure, not its flattened name: `model.name` flattens
            // to `model_name`, the property that selects the Repeater's model.
            let is_model_decl = match k {
                PropertyKey::Simple(ident) => ident == "model",
                PropertyKey::Composed { base, .. } => base == "model",
                PropertyKey::Signal(_) | PropertyKey::Animate(_) | PropertyKey::Mutex(_) => false,
            };
            if is_model_decl && matches!(_t, PropertyType::Unknown) {
                return quote! {};
            }

            // Handle signal declarations
            if k.is_signal() {
                // A signal is a property: one of the type's own would change what it does
                // (`signal cut` on a Rectangle made it erase what is under it).
                if node_type.knows(&k_string) {
                    let msg = format!(
                        "signal `{}` of node '{}': a {} already has a property `{}`; give the signal another name",
                        k_string, id, node_type_str, k_string
                    );
                    return syn::Error::new(k.span(), msg).to_compile_error();
                }
                // Signal declaration - create a signal property
                literals.push(quote! { (stringify!(#k_ident), ::rml_core::PropLiteral::Null) });
                quote! {}
            } else if k_string.starts_with("on_") && k_string.ends_with("_changed") {
                let observed = k_string.trim_start_matches("on_").trim_end_matches("_changed");
                if let Value::Block(oblock) = v {
                    let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                    let id_tok = NodeId(&id);
                    let binding = quote! { engine.bind_node_property_to_callback(#id_tok, #observed, cb_id); };
                    let ctx = format!("on_{}_changed in node '{}'", observed, id);
                    gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx)
                } else {
                    quote! {}
                }
            } else if k_string.starts_with("on_") {
                let event_name = k_string.trim_start_matches("on_");
                
                // Check if this is a custom signal handler
                let is_custom_signal = node.properties.iter().any(|(_, prop_key, _)| {
                    prop_key.is_signal() && prop_key.to_string() == event_name
                });
                
                if is_custom_signal {
                    if let Value::Block(oblock) = v {
                        let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                        let id_tok = NodeId(&id);
                        let binding = quote! { engine.bind_node_property_to_callback(#id_tok, #event_name, cb_id); };
                        let ctx = format!("on_{} in node '{}'", event_name, id);
                        gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx)
                    } else {
                        quote! {}
                    }
                } else {
                    // System event handlers
                    
                    // Check if this is a mouse event and if we're in a MouseArea
                    let is_mouse_event = matches!(event_name, 
                        "mouse_down" | "mouse_up" | "mouse_move" | "mouse_wheel" | 
                        "mouse_enter" | "mouse_leave" | "click"
                    );
                    
                    if event_name == "tick" {
                        if node_type != ItemTypeEnum::Timer {
                            let msg = format!("on_tick can only be used in Timer nodes (node '{}' is a {})", id, node_type_str);
                            return syn::Error::new(k.span(), msg).to_compile_error();
                        }
                        if let Value::Block(oblock) = v {
                            let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                            let temp_node_copy = temp_node.clone();
                            let binding = quote! { engine.register_tick_callback(#temp_node_copy, cb_id); };
                            let ctx = format!("on_tick in node '{}'", id);
                            return gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx);
                        } else {
                            return quote! {};
                        }
                    }

                    if is_mouse_event && node_type != ItemTypeEnum::MouseArea {
                        let msg = format!("on_{} can only be used in MouseArea nodes (node '{}' is a {})", event_name, id, node_type_str);
                        return syn::Error::new(k.span(), msg).to_compile_error();
                    }
                    let is_submit_event = event_name == "submit";
                    if is_submit_event && node_type != ItemTypeEnum::TextEdit {
                        let msg = format!("on_submit can only be used in TextEdit nodes (node '{}' is a {})", id, node_type_str);
                        return syn::Error::new(k.span(), msg).to_compile_error();
                    }

                    let event_type = match event_name {
                        "key_down" => quote! { EventType::KeyDown },
                        "key_up" => quote! { EventType::KeyUp },
                        "key_pressed" => quote! { EventType::KeyPressed },
                        "mouse_down" => quote! { EventType::MouseDown },
                        "mouse_up" => quote! { EventType::MouseUp },
                        "mouse_move" => quote! { EventType::MouseMove },
                        "mouse_wheel" => quote! { EventType::MouseWheel },
                        "mouse_enter" => quote! { EventType::MouseEnter },
                        "mouse_leave" => quote! { EventType::MouseLeave },
                        "click" => quote! { EventType::Click },
                        "window_resize" => quote! { EventType::WindowResize },
                        "window_focus" => quote! { EventType::WindowFocus },
                        "window_lost_focus" => quote! { EventType::WindowLostFocus },
                        "submit" => quote! { EventType::Submit },
                        "char_input" => quote! { EventType::CharInput },
                        // Generated by initializer_ready.
                        "ready" => return quote! {},
                        // The `on_ready` of a component whose instance has its own (expand).
                        name if name.starts_with("ready__") => return quote! {},
                        // Generated by `gen_loader`.
                        "loaded" if node_type == ItemTypeEnum::Loader => return quote! {},
                        _ => {
                            // Unknown handler: a typo (`on_clik`) used to be silently ignored.
                            const KNOWN_EVENTS: &[&str] = &[
                                "ready", "tick", "click", "mouse_down", "mouse_up", "mouse_move",
                                "mouse_wheel", "mouse_enter", "mouse_leave", "key_down", "key_up",
                                "key_pressed", "char_input", "submit", "window_resize",
                                "window_focus", "window_lost_focus", "loaded",
                            ];
                            let signals: Vec<String> = node.properties.iter()
                                .filter(|(_, pk, _)| pk.is_signal())
                                .map(|(_, pk, _)| pk.to_string())
                                .collect();
                            let candidates = KNOWN_EVENTS.iter().copied().chain(signals.iter().map(String::as_str));
                            let hint = match closest_match(event_name, candidates) {
                                Some(c) => format!(" — did you mean `on_{}`?", c),
                                None => String::new(),
                            };
                            let msg = format!(
                                "unknown handler `on_{}` on node '{}'{}\n\
                                 expected `on_<event>` ({}), `on_<signal>` for a `signal` declared on the node, \
                                 or `on_<property>_changed`",
                                event_name, id, hint, KNOWN_EVENTS.join(", ")
                            );
                            return syn::Error::new(k.span(), msg).to_compile_error();
                        }
                    };
                    
                    if let Value::Block(oblock) = v {
                        let block_ts = resolve_block(oblock.clone(), parent_is_repeater, &id, parent_id, properties_mapping, node_hierarchy);
                        let id_tok = NodeId(&id);
                        let binding = quote! { engine.add_event_handler(#event_type, #id_tok, cb_id); };
                        let ctx = format!("on_{} in node '{}'", event_name, id);
                        gen_callback_binding(block_ts, binding, ancestor_is_repeater, &ctx)
                    } else {
                        quote! {}
                    }
                }
            } else {
                
                match v {
                    Value::Block(block) => {
                        // A constant color; otherwise null for now, the initializer binds it.
                        let value = match constant_color(block) {
                            Some(rgba) => literal_tokens(&AbstractValue::Color(rgba)),
                            None => literal_tokens(&AbstractValue::Null),
                        };
                        literals.push(quote! { (stringify!(#k_ident), #value) });
                        quote! {}
                    }
                    _ if k_string != "id" => {
                        let value = literal_tokens(&value_to_abstract_value(v));
                        literals.push(quote! { (stringify!(#k_ident), #value) });
                        quote! {}
                    }
                    _ => {
                        // The `id` property holds the node's id (per item, in a delegate).
                        let id_tok = NodeId(&id);
                        quote! { engine.add_string_prop(#temp_node, "id", &*#id_tok); }
                    }
                }
            }
        }).collect();

    // The `mutex` properties: shared with the threads once created.
    let mutexes: Vec<TokenStream> = node
        .properties
        .iter()
        .filter_map(|(_, k, _)| match k {
            PropertyKey::Mutex(name) => {
                let name = name.to_string();
                Some(quote! { engine.make_shared(#temp_node, #name); })
            }
            _ => None,
        })
        .collect();

    let id_tok = NodeId(&id);
    let item_type = item_type_tokens(node_type);
    let node_code = quote! {
        // With its properties at their default values.
        let #temp_node = engine.create_node(&*#id_tok, #item_type).unwrap();

        // A block each: rustc gives every `let` a scope nested in the one before it, and
        // too deep a nesting overflows its stack (debug info) in a large `rml!`.
        engine.add_literal_props(#temp_node, &[#(#literals),*]);
        #({ #properties })*
        #(#mutexes)*

        #(
            #child_code;
            engine.add_child(#temp_node, #child_temp_nodes);
        )*
    };

    NodeCode { id, node: node_code, fns: functions_code, init: initializer_code }
}

/// A function, its `$` expressions resolved. A component's functions always take `engine`
/// (they are called through `$.instance.name()`); a function of the `rml!` input takes it
/// when it needs it.
fn gen_fn(
    sf: &ScopedFn,
    properties_mapping: &HashMap<String, AbstractValue>,
    node_hierarchy: &[(String, Vec<String>)],
    impure: &HashSet<String>,
) -> TokenStream {
    let marked = transform_dollar_tokens(sf.f.tokens(), &sf.this_id, &sf.parent_id, properties_mapping, node_hierarchy);
    let tokens = strip_id_markers(marked.clone());
    if contains_unresolved_dollar(&tokens) {
        return tokens; // reported by `unresolved_dollars`
    }
    let f: syn::ItemFn = match syn::parse2(tokens) {
        Ok(f) => f,
        Err(e) => {
            let msg = format!("{} — in rml fn `{}`", e, sf.f.name);
            return syn::Error::new(e.span(), msg).to_compile_error();
        }
    };
    let f_name = &f.sig.ident;
    let f_inputs = &f.sig.inputs;
    let f_output = &f.sig.output;
    let f_body = if sf.in_loader {
        let (node, body) = (&sf.this_id, &f.block);
        let called = sf.f.name.to_string();
        let called = called.strip_prefix(&format!("{node}_")).unwrap_or(&called).to_string() + "()";
        quote! { { engine.warn_not_loaded(#node, #called); #body } }
    } else {
        let body = &f.block;
        quote! { #body }
    };
    // A function of a component in a delegate takes the id of the item (`new_id`): its body
    // keeps the marked ids, made the item's by the Repeater (`diversify_ids`).
    let in_delegate = !sf.global && properties_mapping.contains_key(&format!("__in_delegate.{}", sf.this_id));
    if in_delegate && !sf.in_loader {
        let body = match marked.into_iter().last() {
            Some(proc_macro2::TokenTree::Group(g)) => g,
            _ => return quote! { compile_error!("rml fn without a body") },
        };
        let sep = if f_inputs.is_empty() { quote! {} } else { quote! { , } };
        return quote! {
            #[allow(unused_variables)]
            fn #f_name(engine: &mut RmlEngine, new_id: &str #sep #f_inputs) #f_output #body
        };
    }
    if !sf.global || impure.contains(&sf.f.name.to_string()) {
        match f_output {
            syn::ReturnType::Default => quote! { fn #f_name(engine: &mut RmlEngine, #f_inputs) #f_body },
            _ => quote! {
                fn #f_name(engine: &mut RmlEngine, #f_inputs) #f_output
                #f_body
            },
        }
    } else {
        match f_output {
            syn::ReturnType::Default => quote! { fn #f_name(#f_inputs) #f_body },
            _ => quote! { fn #f_name(#f_inputs) #f_output #f_body },
        }
    }
}
