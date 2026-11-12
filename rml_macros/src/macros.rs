
use proc_macro2::Span;
use quote::{format_ident, quote};
use rml_core::prelude::{warn, RED};
use syn::parse::{Parse, ParseBuffer, ParseStream};
use syn::{Ident, Lit, Token, Expr, ExprPath, Member, LitStr};
use rml_core::{AbstractValue, ItemTypeEnum};
use std::collections::HashMap;
use std::fs;
use regex::Regex;
use std::path::Path;

use crate::structs::*;
use crate::format::*;

pub fn load_components_from_path(path: &str) -> Result<Vec<ComponentDefinition>, Box<dyn std::error::Error>> {
    let mut components = Vec::new();
    
    // Get the directory path relative to the current file
    let components_dir = Path::new(path);
    
    if !components_dir.exists() || !components_dir.is_dir() {
        return Err(format!("Component directory '{}' not found", path).into());
    }
    
    // Read all .rml files in the directory
    for entry in fs::read_dir(components_dir)? {
        let entry = entry?;
        let file_path = entry.path();
        
        if file_path.extension().and_then(|s| s.to_str()) == Some("rml") {
            let component_name = file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("UnknownComponent")
                .to_string();

            components.push(ComponentDefinition {
                name: component_name,
                path: file_path.as_path().to_str().unwrap().to_string(),
            });
        }
    }
    
    Ok(components)
}


// Function to parse a property key; it can be a simple identifier or a composed one (base.field)
pub fn parse_property_key(input: ParseStream) -> syn::Result<PropertyKey> {
    let expr: Expr = input.parse()?;
    
    match expr {
        // it's a simple identifier : `width`
        Expr::Path(ExprPath { path, .. }) if path.segments.len() == 1 => {
            let ident = path.segments.first().unwrap().ident.clone();
            Ok(PropertyKey::Simple(ident))
        }
        
        // it's a composed identifier (fake field access) : `layout.fill_width`
        Expr::Field(field_expr) => {
            if let Expr::Path(ExprPath { path, .. }) = &*field_expr.base {
                if path.segments.len() == 1 {
                    let base = path.segments.first().unwrap().ident.clone();
                    
                    if let Member::Named(field_ident) = &field_expr.member {
                        return Ok(PropertyKey::Composed { 
                            base, 
                            field: field_ident.clone() 
                        });
                    }
                }
            }
            Err(input.error("Invalid field access in property"))
        }
        
        _ => Err(input.error("Expected simple identifier or field access (base.field)"))
    }
}

pub fn property_parse(content: &ParseBuffer, pre_parse: bool) -> Result<Value, syn::Error> {
    let value: Value;
    if content.peek(Lit) {
        value = Value::Lit(content.parse()?);
    } else if content.peek(Ident) {
        if content.peek(Ident) && content.peek2(Token![|]) {
            // handle composed values with |
            let mut composed_value = String::new();
            loop {
                // parse identifier
                let ident: Ident = content.parse()?;
                composed_value.push_str(&ident.to_string());
                // look ahead: if next is '|', consume it and continue
                if content.peek(Token![|]) {
                    content.parse::<Token![|]>()?;
                    composed_value.push_str("__");
                    continue;
                }
                // otherwise stop the composed value
                break;
            }
            
            value = Value::Ident(Ident::new(&composed_value, Span::call_site()));
            //println!("the content after : {}, composed value {}", content.to_string(), composed_value);
        } else {
            value = Value::Ident(content.parse()?);
        }
    } else if content.peek(syn::token::Brace) {
        // Just try to parse the block directly and ignore any $ syntax errors for now
        match content.parse::<syn::Block>() {
            Ok(block) => {
                value = Value::Block(block);
            }
            Err(_) => {
                if !pre_parse { warn!("Failed to parse block directly, creating dummy block"); }
                // If parsing fails due to $ syntax, create a dummy block
                value = Value::Ident(Ident::new("test", Span::call_site()));
            }
        }
    } else {
        return Err(content.error("Expected literal, identifier or block"));
    }
    Ok(value)
}

impl RmlParser {
    pub fn empty() -> RmlParser {
        RmlParser { components: HashMap::new(), root_node: RmlNode { _ident: "".to_string(), properties: Vec::new(), children: Vec::new(), functions: Vec::new() } }
    }

    pub fn parse_with_path(input: ParseStream, parent_path: String, pre_parse: bool) -> syn::Result<Self> {
        let mut components = HashMap::new();
        // Parse imports first
        while input.peek(Ident) && input.peek2(LitStr) {
            // Check if this is an import statement by looking ahead
            let fork = input.fork();
            if let Ok(ident) = fork.parse::<Ident>() {
                if ident == "import" {
                    let import: ImportStatement = input.parse()?;
                    
                    // Load components from the import path
                    // Resolve the path: if relative and we have a parent, combine them
                    let resolved_path = if Path::new(&import.path).is_absolute() {
                        // path is absolute
                        import.path.to_string()
                    } else {
                        //get the dir part of the parent path
                        Path::new(&parent_path).parent().unwrap_or(Path::new("")).join(&import.path).to_string_lossy().to_string()
                    };

                    if let Ok(loaded_components) = load_components_from_path(&resolved_path) {
                        for component in loaded_components {
                            let component_name = if let Some(alias) = &import.alias {
                                format!("{}::{}", alias, component.name)
                            } else {
                                component.name.clone()
                            };
                            components.insert(component_name, component);
                        }
                    }
                    continue;
                }
            }
            break;
        }
        
        // Parse the root node
        let root_node = RmlNode::parse_with_flag(input, pre_parse)?;

        Ok(RmlParser {
            components,
            root_node
        })
    }
}


impl Parse for RmlParser {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Self::parse_with_path(input, "".to_string(), false)
    }
}

impl Parse for ImportStatement {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // Parse "import" as an identifier
        let import_keyword: Ident = input.parse()?;
        if import_keyword != "import" {
            return Err(syn::Error::new(import_keyword.span(), "Expected 'import'"));
        }
        
        let path_str: LitStr = input.parse()?;
        let path = path_str.value(); //"components".to_string(); 
        
        let alias = if input.peek(Token![as]) {
            input.parse::<Token![as]>()?;
            let alias_ident: Ident = input.parse()?;
            Some(alias_ident.to_string())
        } else {
            None
        };
        
        Ok(ImportStatement { path, alias })
    }
}

impl Parse for RmlNode {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // Parse par défaut sans pre_parse
        Self::parse_with_flag(input, false)
    }
}

// fn consume_function(tokens: &proc_macro::TokenStream) -> syn::Result<syn::Item> {
//     // Buffer permet de parcourir les tokens sans parsing strict
//     let buffer = Buffer::new(tokens.clone());
//     let mut cursor = buffer.begin();

//     // On consomme le mot-clé `fn`
//     cursor = cursor.skip(); // fn
//     cursor = cursor.skip(); // ident
//     cursor = cursor.skip(); // parenthèses (...), syn gère ça automatiquement

//     // Maintenant on cherche le bloc `{ ... }`
//     let mut depth = 0;

//     loop {
//         if cursor.eof() {
//             break; // sécurité
//         }

//         if let Some((tt, next)) = cursor.token_tree() {
//             match tt {
//                 proc_macro2::TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Brace => {
//                     // Si c’est un bloc, on le consomme d’un coup
//                     depth += 1;
//                     cursor = next;

//                     // Avancer jusqu’à la fin du bloc — syn::Group contient déjà tous les tokens !
//                     // On saute l’intégralité du group
//                     cursor = cursor.skip(); 
//                     depth -= 1;

//                     if depth == 0 {
//                         break; // On a fini de consommer `{ ... }`
//                     }
//                 }
//                 _ => cursor = next,
//             }
//         } else {
//             break;
//         }
//     }

//     // Retourner un dummy propre
//     Ok(syn::parse_quote! {
//         fn dummy_function() {}
//     })
// }

impl RmlNode {
    pub fn parse_with_flag(input: ParseStream, pre_parse: bool) -> syn::Result<Self> {
        // node name can be a sigle Ident or Ident . Ident
        let _ident: Ident = input.parse()?;
        let mut _ident = _ident.to_string();    
        if input.peek(Token![::]) {
            input.parse::<Token![::]>()?;
            let second_ident: Ident = input.parse()?;
            _ident = format!("{}::{}", _ident, second_ident.to_string());
        }

        let content;
        syn::braced!(content in input);

        let mut properties = Vec::new();
        let mut children = Vec::new();
        let mut functions = Vec::new();

        while !content.is_empty() {
            //println!("content : {:?}", content);

            if content.peek(Token![fn]) {
                //let item: syn::Item = content.parse()?;
                let item: syn::Item = match content.parse::<syn::Item>() {
                    Ok(block) => block,
                    Err(_) => {
                        if !pre_parse { warn!("Failed to parse Fn block directly, creating dummy block"); }

                        syn::Item::Fn(syn::ItemFn {
                            attrs: Vec::new(),
                            vis: syn::Visibility::Inherited,
                            sig: syn::Signature {
                                constness: None,
                                asyncness: None,
                                unsafety: None,
                                abi: None,
                                ident: Ident::new("dummy_function", Span::call_site()),
                                generics: Default::default(),
                                inputs: Default::default(),
                                output: syn::ReturnType::Default,
                                variadic: None,
                                fn_token: syn::token::Fn { span: Span::call_site() },
                                paren_token: syn::token::Paren::default(),
                            },
                            block: Box::new(syn::Block {
                                brace_token: syn::token::Brace::default(),
                                stmts: Vec::new(),
                            }),
                        })
                    }
                };

                if let syn::Item::Fn(func) = item {
                    functions.push(func);
                } else {
                    return Err(content.error("Expected function"));
                }
            }
            else {
                // Check for signal declaration first
                if content.peek(Ident) {
                    let fork = content.fork();
                    if let Ok(keyword) = fork.parse::<Ident>() {
                        if keyword == "signal" {
                            // parse signal declaration: signal identifier
                            content.parse::<Ident>()?; // consume "signal" string
                            let signal_name: Ident = content.parse()?;
                            content.parse::<Token![,]>().ok();
                            // add signal as a special property
                            properties.push((PropertyType::Signal, PropertyKey::Signal(signal_name), Value::Ident(Ident::new("signal", Span::call_site()))));
                            continue;
                        }

                        if keyword == "number" || keyword == "bool" || keyword == "string" || keyword == "color" {

                            let property_type = match keyword.to_string().as_str() {
                                "number" => PropertyType::Number,
                                "bool" => PropertyType::Bool,
                                "string" => PropertyType::String,
                                "color" => PropertyType::Color,
                                _ => PropertyType::Unknown,
                            };

                            // parse signal declaration: signal identifier
                            content.parse::<Ident>()?; // consume "signal" string
                            //let fork = content.fork();
                            if let Ok(_key) = parse_property_key(&fork) {
                                if fork.peek(Token![:]) {
                                    // assume it's a property
                                    let key = parse_property_key(&content)?;
                                    content.parse::<Token![:]>()?;
                                    let value = property_parse(&content, pre_parse)?;
                                    content.parse::<Token![,]>().ok();
                                    //println!("trying to parse a property, type {:?}, name {:?}", property_type, key.to_string());
                                    properties.push((property_type, key, value));
                                    continue;
                                }
                            }
                        }
                    }
                }
                
                // will try to parse the property first
                let fork = content.fork();
                
                // try to parse a property key
                if let Ok(_key) = parse_property_key(&fork) {
                    if fork.peek(Token![:]) {
                        // assume it's a property
                        let key = parse_property_key(&content)?;
                        content.parse::<Token![:]>()?;
                        let value = property_parse(&content, pre_parse)?;
                        content.parse::<Token![,]>().ok();
                        //println!("trying to parse a property, name {:?}",  key.to_string());
                        properties.push((PropertyType::Unknown, key, value));
                        continue;
                    }
                }
                
                // if we are here, it's not a property; try to parse a child node
                if content.peek(Ident) {
                    let mut child: RmlNode = RmlNode::parse_with_flag(&content, pre_parse)?;
                    functions.extend(child.functions.clone());
                    child.functions.clear();
                    children.push(child);
                } else {
                    return Err(content.error("Unexpected token"));
                }
            }
        }

        Ok(Self {
            _ident,
            properties,
            children,
            functions,
        })
    }
}


impl RmlNode {

    pub fn generate_with_components_and_counter(
        &mut self,
        components: &HashMap<String, ComponentDefinition>,
        id_counter: &mut u32,
        properties_mapping: &HashMap<String, AbstractValue>,
        node_hierarchy: &Vec<(String, Vec<String>)>,
        parent_id: &str,
        parent_is_repeater: bool,
        ancestor_is_repeater: bool,
    ) -> GenResult {
        let node_type_str = self._ident.to_string();

        // Check if this is a custom component
        if let Some(component_def) = components.get(&node_type_str) {
            // For custom components, we expand them by generating the component's node
            // and applying the properties passed to the component
            let cmp = self.generate_custom_component_with_counter(
                components,
                component_def,
                id_counter,
                properties_mapping,
                node_hierarchy,
                parent_id,
                parent_is_repeater,
                ancestor_is_repeater,);
            return cmp;
        }
        else {
            println!("NOT FOUND node type: {} {:?}", node_type_str, components);
        }

        let node_type = match node_type_str.as_str() {
            "Node" => ItemTypeEnum::Node,
            "Rectangle" => ItemTypeEnum::Rectangle,
            "Text" => ItemTypeEnum::Text,
            "MouseArea" => ItemTypeEnum::MouseArea,
            "Texture" => ItemTypeEnum::Texture,
            "Repeater" => ItemTypeEnum::Repeater,
            "Column" => ItemTypeEnum::Column,
            _ => panic!("Unknown node type: {}", node_type_str),
        };
        
        // search for the id property and generate a uuid if not found
        let id = self
            .properties
            .iter()
            .find_map(|(_t, k, v)| {
                if k.to_string() == "id" { 
                    Some(v.to_string()) 
                } else { 
                    None 
                }
            })
            .unwrap_or_else(|| {
                let n_id = format!("generated_id_{}", id_counter);
                *id_counter += 1;
                n_id
            });

        //println!("Generating node of type '{}' with id '{}'", node_type_str, id);

        let temp_node = format_ident!("temp_node_{}", id);

        let child_results: Vec<GenResult> = self
                .children
                //.iter()
                .iter_mut()
                .map(|child| child.generate_with_components_and_counter(
                    components,
                    id_counter,
                    properties_mapping,
                    node_hierarchy,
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

        if node_type != ItemTypeEnum::Repeater {
            repeater_child_functions = Vec::new();

            child_temp_nodes = child_results
                .iter()
                .map(|(id, _, _, _)| {
                    let child_temp_var = format_ident!("temp_node_{}", id);
                    quote! { #child_temp_var }
                })
                .collect();

            child_code = child_results
                .iter()
                .map(|(_, code, _, _)| code.clone())
                .collect();

            child_functions = child_results
                .iter()
                .map(|(_, _, functions, _)| functions.clone())
                .collect();

            initializer_of_childs = child_results
                .iter()
                .map(|(_, _, _, initializer)| initializer.clone())
                .collect();
        }
        else {
            initializer_of_childs = Vec::new();
            child_code = Vec::new();
            child_temp_nodes = Vec::new();
            child_functions = Vec::new();

            let r_child_nodes_id: Vec<String> = child_results
                .iter()
                .map(|(id, _, _, _)| {
                    id.to_string()
                })
                .collect();
            if r_child_nodes_id.len() != 1 {
                panic!("Repeater node must have only one child");
            }
            let r_child_node_id = r_child_nodes_id[0].clone();
            let child_temp_var = format_ident!("temp_node_{}", r_child_node_id);
            let r_child_node = quote! { #child_temp_var };

            let r_child_codes: Vec<proc_macro2::TokenStream> = child_results
                .iter()
                .map(|(_, code, _, _)| code.clone())
                .collect();
            let r_child_code = r_child_codes[0].clone();

            let r_child_functions: Vec<proc_macro2::TokenStream> = child_results
                .iter()
                .map(|(_, _, functions, _)| functions.clone())
                .collect();
            let r_child_functions = r_child_functions[0].clone();

            let r_child_initializers: Vec<proc_macro2::TokenStream> = child_results
                .iter()
                .map(|(_, _, _, initializer)| initializer.clone())
                .collect();
            let r_child_initializer = r_child_initializers[0].clone();

            // transform the dollar_this and dollar_parent in the child code
            println!("Repeater child id: {}", r_child_node_id);
            println!("Repeater id: {}", id);
            println!("Parent id: {}", parent_id);

            // the child of a repeater (that must be unique) will be generated by the repeater itself,
            // and can be instantiated and deleted multiple times at runtime
            // due to the nature of the rml build system, there is no way to generate the child node code at runtime
            // instead we can generate the static part (functions, callbacks) at compile time, and the dynamic part (node creation, bindings) at runtime

            // all the child creation must be placed in a special function that will be called by the repeater
            // the input of the function will be the index of the item to create
            // the function name will be unique to avoid name clashes, composed of the repeater id and a suffix "_create_item"

            let block_string = format!("{}", quote! { #r_child_initializer });
            let block_string = transform_dollar_this_parent_syntax(&r_child_node_id, &id, &block_string, properties_mapping, node_hierarchy);
            let r_child_initializer : proc_macro2::TokenStream = block_string.parse().unwrap();

            let block_string = format!("{}", quote! { #r_child_code });
            let block_string = transform_dollar_this_parent_syntax(&r_child_node_id, &id, &block_string, properties_mapping, node_hierarchy);
            let r_child_code : proc_macro2::TokenStream = block_string.parse().unwrap();

            // a last thing, we need to diversify all the ids in the child code for each call of the repeater create function
            let mut replacement_map= Vec::new();
            collect_children(node_hierarchy, &id, &mut replacement_map);

            //let replacement_map = generate_id_replacement_map(&r_child_code.to_string(), node_hierarchy);
            println!("Replacement map: {:?}", replacement_map);

            // but we can't just replace the ids in the code, we need to replace only the id string def by 
            // format!("{}_{}", id_in_map, new_id.to_string())

            let mut r_child_code_string = r_child_code.to_string();
            let mut r_child_initializer_string = r_child_initializer.to_string();
            for id in replacement_map {
                let replacement = format!("format!(\"{id}_{{}}\", new_id.clone()).as_str()");
                r_child_code_string = r_child_code_string.replace( &format!("\"{}\"", id), &replacement);
                r_child_code_string = r_child_code_string.replace( &format!("\"\"{}\"\"", id), &replacement);
                r_child_initializer_string = r_child_initializer_string.replace( &format!("\"{}\"", id), &replacement);
                r_child_initializer_string = r_child_initializer_string.replace( &format!("\"\"{}\"\"", id), &replacement);
            }
            let r_child_code : proc_macro2::TokenStream = r_child_code_string.parse().unwrap();
            let r_child_initializer : proc_macro2::TokenStream = r_child_initializer_string.parse().unwrap();

            
            let repeater_create_function_name = format_ident!("{}_create_item", id);
            //let repeater_delete_function_name = format_ident!("{}_delete_item", id);
            let repeater_create_function = quote! {
                fn #repeater_create_function_name(engine: &mut RmlEngine, index: u32) -> u32 {

                    let random_part: u32 = index;//uuid::Uuid::new_v4().as_u128() as u32;
                    //let new_id = format!("{}", random_part); //"666";
                    let s = format!("{}", random_part);   // String
                    let new_id: Arc<str> = Arc::from(s);  // Arc<str>

                    let repeater_node = engine.get_node_id(#id).unwrap();

                    #r_child_functions
                    #r_child_code;
                    engine.add_child(repeater_node, #r_child_node);
                    let prop = engine.add_property(Property::new(AbstractValue::Number(index as f32)));
                    engine.add_property_to_node(#r_child_node, "index".to_string(), prop);

                    #r_child_initializer

                    0
                }
            };

            // todo create delete functions
            // one to delete a specific item by id
            // one to delete all items
            // this function must delete in cascade the targeted items
            // todo add a function to remove all bindings and callbacks associated to none

            let mut tmp_fn_vec = Vec::new();
            tmp_fn_vec.push(repeater_create_function);
            //tmp_fn_vec.push(repeater_delete_function);
            repeater_child_functions = tmp_fn_vec;
        }

        let initializer: Vec<proc_macro2::TokenStream> = self
            .properties
            .iter()
            .map(|(_t, k, v)| {
                let k_string = k.to_string();
                let k_ident = k.to_ident();
                
                // it's a binding
                if !k_string.starts_with("on_") && !k_string.ends_with("_changed") {
                    let value = match v {
                        Value::Block(oblock) => {
                            let block_string = format!("{}", quote! { #oblock });
                            let block;
                            if !parent_is_repeater {                   
                                // replace dollar_this and dollar_parent usage in the block
                                println!("Transforming block string for node id '{}', parent id '{}'", id, parent_id);
                                let block_string = transform_dollar_this_parent_syntax(&id, &parent_id, &block_string, properties_mapping, node_hierarchy);
                                block = syn::parse_str::<syn::Block>(&block_string).unwrap();
                            }
                            else { block = oblock.clone(); }

                            // find the property on wich depend the callback, we will need to analyze the block code
                            // and compare the property names in the block with the property names in the engine
                            // get block in string
                            let block_string = format!("{}", quote! { #block });
                            let related_property = find_related_property_for_binding(id.clone(), k_string, block_string);
                            // Generate the binding calls
                            let binding_calls: Vec<proc_macro2::TokenStream> = related_property.iter().map(|(node, prop)| {
                                quote! {
                                    engine.bind_node_property_to_callback(#node, #prop, cb_id);
                                }
                            }).collect();

                            let temp_node_copy = temp_node.clone();

                            if ancestor_is_repeater {
                                quote! {
                                    {
                                        let new_id_b = new_id.clone();
                                        let new_id = new_id.clone();
                                        // here we set the property created in the properties part, this code will be executed in the initializer stage
                                        let value: AbstractValue = #block .into();
                                        let node_name = engine.get_node(#temp_node_copy).unwrap().id.clone();
                                        engine.set_property_of_node(&node_name, stringify!(#k_ident), value);
                                        
                                        let captured_node = #temp_node;
                                        // create a callback to set the property when the related property used in the block changes
                                        let cb_id = engine.add_callback( move |engine| {
                                            let value: AbstractValue = #block .into();
                                            let node_name = engine.get_node( captured_node ).unwrap().id.clone();
                                            engine.set_property_of_node(&node_name, stringify!(#k_ident), value);
                                        });
                                        let new_id = new_id_b.clone();
                                    
                                        // bind the property to the callback for each related property
                                        #(#binding_calls)*
                                    } 
                                }   
                            } else {
                                quote! {
                                    // here we set the property created in the properties part, this code will be executed in the initializer stage
                                    let value: AbstractValue = #block .into();
                                    let node_name = engine.get_node(#temp_node_copy).unwrap().id.clone();
                                    engine.set_property_of_node(&node_name, stringify!(#k_ident), value);
                                    
                                    let captured_node = #temp_node;
                                    // create a callback to set the property when the related property used in the block changes
                                    let cb_id = engine.add_callback( move |engine| {
                                        let value: AbstractValue = #block .into();
                                        let node_name = engine.get_node( captured_node ).unwrap().id.clone();
                                        engine.set_property_of_node(&node_name, stringify!(#k_ident), value);
                                    });
                                
                                    // bind the property to the callback for each related property
                                    #(#binding_calls)*
                                }
                            }
                        }
                        _ => { quote! {} }
                    };
                    value
                }
                // it's an initializer
                // todo add bindings for ready event
                else if k_string.starts_with("on_ready") {
                    let value = match v {
                        Value::Block(oblock) => {
                            let block_string = format!("{}", quote! { #oblock });
                            let block;
                            if !parent_is_repeater {                   
                                // replace dollar_this and dollar_parent usage in the block
                                println!("Transforming block string for node id '{}', parent id '{}'", id, parent_id);
                                let block_string = transform_dollar_this_parent_syntax(&id, &parent_id, &block_string, properties_mapping, node_hierarchy);
                                block = syn::parse_str::<syn::Block>(&block_string).unwrap();
                            }
                            else { block = oblock.clone(); }
                            quote! {
                                // this code will be executed in the initializer stage
                                #block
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

        let initializer_code = quote! {
            #(#initializer)*
            #(#initializer_of_childs)*
        };

        let functions: Vec<proc_macro2::TokenStream> = self
            .functions
            .iter()
            .map(|f| {

                println!("Function : {:#?}", f.sig.ident.clone());

                let f_name = f.sig.ident.clone();
                let f_inputs = f.sig.inputs.clone();
                let f_output = f.sig.output.clone();
                let f_body = inject_engine_in_block((*f.block).clone(), false);

                let res = match f_output {
                    syn::ReturnType::Default => {
                        quote! { fn #f_name(engine: &mut RmlEngine, #f_inputs) #f_body }
                    }
                    _ => {
                        quote! {
                            fn #f_name(engine: &mut RmlEngine, #f_inputs) #f_output
                            #f_body
                        }
                    }
                };
                res
            })
            .collect();

        let functions_code = quote! {
            #(#functions)*
            #(#child_functions)*
            #(#repeater_child_functions)*
        };

        // Generate the properties code
        // We need to check if the property is a block with initializer, a callback or a value
        let properties: Vec<proc_macro2::TokenStream> = self
            .properties
            .iter()
            .map(|(_t, k, v)| {
                let k_string = k.to_string();
                let k_ident = k.to_ident();
                
                // Handle signal declarations
                if k.is_signal() {
                    // Signal declaration - create a signal property
                    quote! {
                        let prop_id = engine.add_property(Property::new(AbstractValue::Null));
                        engine.add_property_to_node(#temp_node, stringify!(#k_ident).to_string(), prop_id);
                    }
                } else if k_string.starts_with("on_") && k_string.ends_with("_changed") {
                    // Property change callbacks
                    let observed = k_string.trim_start_matches("on_").trim_end_matches("_changed");
                    if let Value::Block(oblock) = v {
                        let block;
                        if !parent_is_repeater {                   
                            // replace dollar_this and dollar_parent usage in the block
                            let block_string = format!("{}", quote! { #oblock });
                            let block_string = transform_dollar_this_parent_syntax(&id, &parent_id, &block_string, properties_mapping, node_hierarchy);
                            block = syn::parse_str::<syn::Block>(&block_string).unwrap();
                        }
                        else { block = oblock.clone(); }

                        if ancestor_is_repeater {
                            quote! {
                                {
                                    let new_id_b = new_id.clone();
                                    let new_id = new_id.clone();
                                    let cb_id = engine.add_callback( move |engine| #block );
                                    let new_id = new_id_b.clone();
                                    engine.bind_node_property_to_callback(#id, #observed, cb_id);
                                } 
                            }   
                        } else {
                            quote! {
                                let cb_id = engine.add_callback( move |engine| #block );
                                engine.bind_node_property_to_callback(#id, #observed, cb_id);
                            }
                        }

                    } else {
                        quote! {}
                    }
                } else if k_string.starts_with("on_") {
                    let event_name = k_string.trim_start_matches("on_");
                    
                    // Check if this is a custom signal handler
                    let is_custom_signal = self.properties.iter().any(|(_, prop_key, _)| {
                        prop_key.is_signal() && prop_key.to_string() == event_name
                    });
                    
                    if is_custom_signal {
                        // Custom signal handler
                        if let Value::Block(oblock) = v {
                            let block;
                            if !parent_is_repeater {                   
                                // replace dollar_this and dollar_parent usage in the block
                                let block_string = format!("{}", quote! { #oblock });
                                let block_string = transform_dollar_this_parent_syntax(&id, &parent_id, &block_string, properties_mapping, node_hierarchy);
                                block = syn::parse_str::<syn::Block>(&block_string).unwrap();
                            }
                            else { block = oblock.clone(); }

                            if ancestor_is_repeater {
                                quote! {
                                    {
                                        let new_id_b = new_id.clone();
                                        let new_id = new_id.clone();
                                        let cb_id = engine.add_callback( move |engine| #block );
                                        let new_id = new_id_b.clone();
                                        engine.bind_node_property_to_callback(#id, #event_name, cb_id );
                                    } 
                                }   
                            } else {
                                quote! {
                                    let cb_id = engine.add_callback( move |engine| #block );
                                    engine.bind_node_property_to_callback(#id, #event_name, cb_id );
                                }
                            }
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
                        
                        if is_mouse_event && node_type != ItemTypeEnum::MouseArea {
                            // Mouse events are only allowed on MouseArea nodes
                            panic!("Mouse events can only be used in MouseArea nodes");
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
                            _ => return quote! {}, // Unknown event type
                        };
                        
                        if let Value::Block(oblock) = v {
                            let block;
                            if !parent_is_repeater {                   
                                // replace dollar_this and dollar_parent usage in the block
                                let block_string = format!("{}", quote! { #oblock });
                                let block_string = transform_dollar_this_parent_syntax(&id, &parent_id, &block_string, properties_mapping, node_hierarchy);
                                block = syn::parse_str::<syn::Block>(&block_string).unwrap();
                            }
                            else { block = oblock.clone(); }

                            if ancestor_is_repeater {
                                quote! {
                                    {
                                        let new_id_b = new_id.clone();
                                        let new_id = new_id.clone();
                                        let cb_id = engine.add_callback( move |engine| #block );
                                        let new_id = new_id_b.clone();
                                        engine.add_event_handler( #event_type, #id, cb_id );
                                    } 
                                }   
                            } else {
                                quote! {
                                    let cb_id = engine.add_callback( move |engine| #block );
                                    engine.add_event_handler( #event_type, #id, cb_id );
                                }
                            }
                        } else {
                            quote! {}
                        }
                    }
                } else {
                    let value = match v {
                        Value::Block(_block) => {
                            quote! {
                                let prop_id = engine.add_property(Property::new( AbstractValue::Null ));
                                engine.add_property_to_node(#temp_node, stringify!(#k_ident).to_string() , prop_id);
                                // we set the property to null for now, we will set it later in the initializer
                            }
                        }
                        _ => {
                            let value = value_to_abstract_value(v);
                            quote! {
                                let prop_id = engine.add_property(Property::new( #value ));
                                engine.add_property_to_node(#temp_node, stringify!(#k_ident).to_string() , prop_id);
                            }   
                        }
                    };
                    value
                }
            }).collect();

        let node_code = quote! {
            let #temp_node = engine.add_node(
                #id.to_string(),
                #node_type,
                HashMap::new(),
            ).unwrap();

            // create default properties for all nodes
            engine.create_property(#temp_node, "node_name".to_string(), AbstractValue::String(#node_type_str.to_string()));
            engine.create_property(#temp_node, "x".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "y".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "width".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "height".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "computed_x".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "computed_y".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "computed_width".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "computed_height".to_string(), AbstractValue::Number(0.0));
            engine.create_property(#temp_node, "anchors".to_string(), AbstractValue::String("".to_string()));
            engine.create_property(#temp_node, "visible".to_string(), AbstractValue::Bool(true));

            #(#properties)*

            #(
                #child_code;
                engine.add_child(#temp_node, #child_temp_nodes);
            )*
        };

        (id, node_code, functions_code, initializer_code)
    }

    fn generate_custom_component_with_counter(
        &mut self,
        parent_components: &HashMap<String, ComponentDefinition>,
        component_def: &ComponentDefinition,
        id_counter: &mut u32,
        properties_mapping: &HashMap<String, AbstractValue>,
        node_hierarchy: &Vec<(String, Vec<String>)>,
        parent_id: &str,
        parent_is_repeater: bool,
        ancestor_is_repeater: bool
    ) -> GenResult {
        // Read and parse the component file
        let file_content = fs::read_to_string(&component_def.path).unwrap();

        // we need to perform the id diversification in advance
        // to be able to find it in the properties_mapping

        // find id: value in file_content with a regex (without quotes)
        let re = Regex::new(r#"id:\s*(\w+)"#).unwrap();
        let file = file_content.clone();
        let original_id = re.captures(&file)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str())
            .unwrap_or("");

        // maybe there is id property in self.properties, so we need to use that instead
        let n_id = self.properties.iter().find_map(|(_t, k, v)| {
            if k.to_string() == "id" { 
                Some(v.to_string()) 
            } else { 
                None 
            }
        }).unwrap_or_else(|| {
            let n_id = format!("generated_id_{}", id_counter);
            *id_counter += 1;
            n_id
        });
        // add it to self.properties if not present
        if !self.properties.iter().any(|(_t, k, _v)| k.to_string() == "id") {
            self.properties.push((PropertyType::String, PropertyKey::Simple(Ident::new("id", Span::call_site())), Value::Lit(Lit::Str(syn::LitStr::new(&n_id, Span::call_site())))));
        }

        let file_content = if !original_id.is_empty() {
            file_content.replace(original_id, &n_id)
        } else {
            file_content
        };

        let file_content = transform_dollar_syntax(&file_content, properties_mapping, node_hierarchy);
        let tokens: proc_macro::TokenStream = file_content.parse().unwrap();

        let res= syn::parse::Parser::parse(|input: ParseStream| {
          RmlParser::parse_with_path(input, component_def.path.clone(), false)
        }, tokens.clone()).unwrap();

        let (mut component_node, mut components) = (res.root_node, res.components);

        // Override the component's properties with the ones passed to this instance
        for (prop_type, prop_key, prop_value) in &self.properties {
            // Find if this property already exists in the component
            if let Some(existing_prop) = component_node.properties.iter_mut().find(|(_, k, _)| k.to_string() == prop_key.to_string()) {
                existing_prop.2 = prop_value.clone();
            } else {
                // Add new property
                component_node.properties.push((prop_type.clone(), prop_key.clone(), prop_value.clone()));
            }
        }
        
        // Add children from this instance to the component
        component_node.children.extend(self.children.clone());
        components.extend(parent_components.clone());
        
        // Generate the component with the applied properties
        let component_gen_res = component_node.generate_with_components_and_counter(
            &components, 
            id_counter,
            properties_mapping,
            node_hierarchy,
            parent_id,
            parent_is_repeater,
            ancestor_is_repeater
        );
        let new_id = component_gen_res.0.clone();

        // replace the original id present in the component (in callbacks) with the new id
        let mut component_code = component_gen_res.1;
        let mut functions_code = component_gen_res.2;
        let mut initializer_code = component_gen_res.3;
        
        // Only do replacement if we have an original_id to replace
        if !original_id.is_empty() {
            // Replace in component code
            let component_str = component_code.to_string();
            let new_component_str = component_str.replace(&original_id, &new_id);
            //let new_component_str = transform_dollar_syntax(&new_component_str);
            component_code = new_component_str.parse().unwrap_or(component_code);
            
            // Replace in functions code
            let functions_str = functions_code.to_string();
            let new_functions_str = functions_str.replace(&original_id, &new_id);
            //let new_functions_str = transform_dollar_syntax(&new_functions_str);
            functions_code = new_functions_str.parse().unwrap_or(functions_code);
            
            // Replace in initializer code
            let initializer_str = initializer_code.to_string();
            let new_initializer_str = initializer_str.replace(&original_id, &new_id);
            //let new_initializer_str = transform_dollar_syntax(&new_initializer_str);
            initializer_code = new_initializer_str.parse().unwrap_or(initializer_code);
        }

        (new_id, component_code, functions_code, initializer_code)
    }

    pub fn pre_generate_with_components_and_counter(&mut self, components: &HashMap<String, ComponentDefinition>, id_counter: &mut u32) ->
        (HashMap<String, AbstractValue>, Vec<(String, Vec<String>)>)
    {
        
        let node_type_str = self._ident.to_string();

        // Check if this is a custom component
        if let Some(component_def) = components.get(&node_type_str) {
            // For custom components, we expand them by generating the component's node
            // and applying the properties passed to the component
            let cmp = self.pre_generate_custom_component_with_counter(components, component_def, id_counter);
            return cmp;
        }
        
        // search for the id property and generate a uuid if not found
        let id: String = self
            .properties
            .iter()
            .find_map(|(_t, k, v)| {
                if k.to_string() == "id" { 
                    Some(v.to_string()) 
                } else { 
                    None 
                }
            })
            .unwrap_or_else(|| {
                let n_id = format!("generated_id_{}", id_counter);
                *id_counter += 1;
                n_id
            });
        // add it to self.properties if not present
        if !self.properties.iter().any(|(_t, k, _v)| k.to_string() == "id") {
            self.properties.push((PropertyType::String, PropertyKey::Simple(Ident::new("id", Span::call_site())), Value::Lit(Lit::Str(syn::LitStr::new(&id, Span::call_site())))));
        }

        //println!("Pre-generating node of type: {} with id: {}", self._ident, id);

        let mut node_hierachy: Vec<(String, Vec<String>)> = Vec::new();
        let mut childs_hierachy: Vec<String> = Vec::new();
        // for each child, we need to merge the hashmap into a single one
        let mut merged_child_results: HashMap<String, AbstractValue> = HashMap::new();
        for i in 0..self.children.len() {
            
            let child_id: String = self.children[i]
                .properties
                .iter()
                .find_map(|(_t, k, v)| {
                    if k.to_string() == "id" { 
                        Some(v.to_string()) 
                    } else { 
                        None 
                    }
                })
                .unwrap_or_else(|| {
                    let n_id = format!("generated_id_{}", id_counter);
                    *id_counter += 1;
                    n_id
                });
                // add it to self.properties if not present
            if !self.children[i].properties.iter().any(|(_t, k, _v)| k.to_string() == "id") {
                self.children[i].properties.push((PropertyType::String, PropertyKey::Simple(Ident::new("id", Span::call_site())), Value::Lit(Lit::Str(syn::LitStr::new(&child_id.clone(), Span::call_site())))));
            }
            childs_hierachy.push(child_id.clone());

            let res = self.children[i].pre_generate_with_components_and_counter(components, id_counter);
            merged_child_results.extend(res.0);
            node_hierachy.extend(res.1);
        }

        node_hierachy.push((id.clone(), childs_hierachy));

        let mut properties: HashMap<String, AbstractValue> = self
            .properties
            .iter()
            .map(|(t, k, _v)| {
                let k_string = k.to_string();
                
                // Handle signal declarations
                if k.is_signal() {
                    (format!("{}.{}", id, k.to_string()), AbstractValue::Null)
                } else if k_string.starts_with("on_") && k_string.ends_with("_changed") {
                    (format!("{}.{}", id, k.to_string()), AbstractValue::Null)
                } else if k_string.starts_with("on_") {
                    (format!("{}.{}", id, k.to_string()), AbstractValue::Null)
                } else {
                    let value_type= match t {
                        PropertyType::Number => AbstractValue::Number(0.0),
                        PropertyType::Bool => AbstractValue::Bool(false),
                        PropertyType::String => AbstractValue::String("".to_string()),
                        PropertyType::Color => AbstractValue::Color(RED),
                        _ => AbstractValue::Null,
                    };

                    (format!("{}.{}", id, k.to_string()), value_type)
                    //value
                }
            }).collect();

        properties.extend(merged_child_results);

        if properties.get(&format!("{}.node_name", id)).is_none() {
            properties.insert(format!("{}.{}", id, "node_name"), AbstractValue::String("".to_string()));
        }
        if properties.get(&format!("{}.x", id)).is_none() {
            properties.insert(format!("{}.{}", id, "x"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.y", id)).is_none() {
            properties.insert(format!("{}.{}", id, "y"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.width", id)).is_none() {
            properties.insert(format!("{}.{}", id, "width"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.height", id)).is_none() {
            properties.insert(format!("{}.{}", id, "height"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.computed_x", id)).is_none() {
            properties.insert(format!("{}.{}", id, "computed_x"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.computed_y", id)).is_none() {
            properties.insert(format!("{}.{}", id, "computed_y"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.computed_width", id)).is_none() {
            properties.insert(format!("{}.{}", id, "computed_width"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.computed_height", id)).is_none() {
            properties.insert(format!("{}.{}", id, "computed_height"), AbstractValue::Number(0.0));
        }
        if properties.get(&format!("{}.anchors", id)).is_none() {
            properties.insert(format!("{}.{}", id, "anchors"), AbstractValue::String("".to_string()));
        }
        if properties.get(&format!("{}.visible", id)).is_none() {
            properties.insert(format!("{}.{}", id, "visible"), AbstractValue::Bool(false));
        }

        (properties, node_hierachy)
    }
    
    fn pre_generate_custom_component_with_counter(&self, parent_components: &HashMap<String, ComponentDefinition>, component_def: &ComponentDefinition, id_counter: &mut u32) -> 
        (HashMap<String, AbstractValue>, Vec<(String, Vec<String>)>)
    {
        // Read and parse the component file
        let file_content = fs::read_to_string(&component_def.path).unwrap();
        let tokens: proc_macro::TokenStream = file_content.parse().unwrap();

        let mut res = RmlParser::empty();
        match syn::parse::Parser::parse(|input: ParseStream| {
            res = RmlParser::parse_with_path(input, component_def.path.clone(), true).unwrap();
            Ok(RmlParser::empty())
        }, tokens.clone()) {
            Ok(r) => r,
            Err(_) => {
                RmlParser::empty()
            }
        };

        let (mut component_node, mut components) = (res.root_node, res.components);

        // remove id property if exist
        component_node.properties.retain(|(_, k, _)| k.to_string() != "id".to_string());

        components.extend(parent_components.clone());

        // Override the component's properties with the ones passed to this instance
        for (prop_type, prop_key, prop_value) in &self.properties {
            // Find if this property already exists in the component
            if let Some(existing_prop) = component_node.properties.iter_mut().find(|(_, k, _)| k.to_string() == prop_key.to_string()) {
                existing_prop.2 = prop_value.clone();
                if !matches!(prop_type, PropertyType::Unknown) {
                    warn!("Property type defined in component cannot be overridden: {:#?} in {}", prop_key, component_def.name);
                }

            } else {
                // Add new property
                component_node.properties.push((prop_type.clone(), prop_key.clone(), prop_value.clone()));
            }
        }
        
        // Add children from this instance to the component
        component_node.children.extend(self.children.clone());
        
        // Generate the component with the applied properties
        component_node.pre_generate_with_components_and_counter(&components, id_counter)
    }
}