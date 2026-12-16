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
    let r_child_code = diversify_ids(r_child_code, &per_item);
    let r_child_initializer = diversify_ids(r_child_initializer, &per_item);

    let create_fn_name     = format_ident!("{}_create_item", id);
    let delete_fn_name     = format_ident!("{}_delete_item", id);
    let delete_all_fn_name = format_ident!("{}_delete_all",  id);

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

    let create_fn = quote! {
        fn #create_fn_name(engine: &mut RmlEngine, index: u32) -> u32 {
            let s = format!("{}", index);
            let new_id: ::std::sync::Arc<str> = ::std::sync::Arc::from(s);

            let repeater_node = engine.get_node_id(#id).unwrap();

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
    };

    let delete_fn = quote! {
        fn #delete_fn_name(engine: &mut RmlEngine, index: u32) {
            let item_id = format!("{}_{}", #r_child_node_id, index);
            if let Some(node_id) = engine.get_node_id(&item_id) {
                engine.remove_node(node_id);
            }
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

            if !k_string.starts_with("on_") && !k_string.ends_with("_changed") {
                let value = match v {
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

        let repeater_create_fn = format_ident!("{}_create_item", id);
        let repeater_delete_fn = format_ident!("{}_delete_item", id);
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
        quote! {
            // If the Repeater has an explicit `model_name` prop set at init time, use it.
            // This lets a component forward a caller-supplied model name via a reactive binding.
            {
                let _mn = engine.get_string_property_of_node(#id_tok, "model_name", #model_name_tok.to_string());
                let _mn = if _mn.is_empty() { #model_name_tok.to_string() } else { _mn };
                // Collect declared model.X role names for notify support.
                let _roles: &[&str] = &[ #(#role_names),* ];
                engine.model_attach(&_mn, #id_tok, #tmpl_root_tok, #repeater_create_fn, #repeater_delete_fn, _roles);
            }
            {
                let _r_count = engine.get_number_property_of_node(#id_tok, "item_count", 0.0) as u32;
                for _r_i in 0 .. _r_count {
                    #repeater_create_fn(engine, _r_i);
                }
            }
        }
    } else {
        quote! {}
    };

    // Order: property bindings → children → Repeater item creation → on_ready.
    // on_ready runs last so all children (including Repeater instances) exist.
    let initializer_code = quote! {
        #(#initializer_props)*
        #(#initializer_of_childs)*
        #auto_repeater_init
        #loader_init
        #(#initializer_ready)*
    };

    let functions: Vec<proc_macro2::TokenStream> = node
        .functions
        .iter()
        .map(|sf| gen_fn(sf, properties_mapping, node_hierarchy, impure))
        .collect();

    let functions_code = quote! {
        #(#functions)*
        #(#child_functions)*
        #(#repeater_child_functions)*
    };

    // Generate the properties code
    // We need to check if the property is a block with initializer, a callback or a value
    let properties: Vec<proc_macro2::TokenStream> = node
        .properties
        .iter()
        .filter(|(_, k, _)| !matches!(k, PropertyKey::Animate(_)))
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
                PropertyKey::Signal(_) | PropertyKey::Animate(_) => false,
            };
            if is_model_decl && matches!(_t, PropertyType::Unknown) {
                return quote! {};
            }

            // Handle signal declarations
            if k.is_signal() {
                // Signal declaration - create a signal property
                quote! {
                    let prop_id = engine.add_property(Property::new(AbstractValue::Null));
                    engine.add_property_to_node(#temp_node, stringify!(#k_ident), prop_id);
                }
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
                    if is_submit_event && node_type != ItemTypeEnum::TextInput {
                        let msg = format!("on_submit can only be used in TextInput nodes (node '{}' is a {})", id, node_type_str);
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
                    Value::Block(_block) => {
                        quote! {
                            let prop_id = engine.add_property(Property::new( AbstractValue::Null ));
                            engine.add_property_to_node(#temp_node, stringify!(#k_ident), prop_id);
                            // we set the property to null for now, we will set it later in the initializer
                        }
                    }
                    _ => {
                        // The `id` property holds the node's id (per item, in a delegate).
                        let value = if k_string == "id" {
                            let id_tok = NodeId(&id);
                            quote! { AbstractValue::String(#id_tok.to_string()) }
                        } else {
                            let value = value_to_abstract_value(v);
                            quote! { #value }
                        };
                        quote! {
                            let prop_id = engine.add_property(Property::new( #value ));
                            engine.add_property_to_node(#temp_node, stringify!(#k_ident), prop_id);
                        }   
                    }
                }
            }
        }).collect();

    let id_tok = NodeId(&id);
    let item_type = item_type_tokens(node_type);
    let node_code = quote! {
        // With its properties at their default values.
        let #temp_node = engine.create_node(#id_tok.to_string(), #item_type).unwrap();

        // A block each: rustc gives every `let` a scope nested in the one before it, and
        // too deep a nesting overflows its stack (debug info) in a large `rml!`.
        #({ #properties })*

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
    let tokens = transform_dollar_tokens(sf.f.tokens(), &sf.this_id, &sf.parent_id, properties_mapping, node_hierarchy);
    let tokens = strip_id_markers(tokens);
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
