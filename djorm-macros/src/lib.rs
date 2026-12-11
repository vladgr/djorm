use heck::{ToSnakeCase, ToUpperCamelCase};
use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use proc_macro_crate::{crate_name, FoundCrate};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::visit_mut::{self, VisitMut};
use syn::{
    parse_macro_input, parse_quote, Attribute, Data, DeriveInput, Expr, Field, Fields, Ident, Lit,
    LitBool, LitInt, LitStr, Meta, Path, Token, Type,
};

#[cfg(test)]
mod tests;

mod relation;
use relation::{ForeignKey, ManyToMany};

/// Declare a SeaORM model and register it with Djorm.
///
/// `table` is required. `app` is inferred from `apps::<app>::models` unless
/// explicitly supplied. A missing primary key becomes an `id: i64` field.
#[proc_macro_attribute]
pub fn model(args: TokenStream, input: TokenStream) -> TokenStream {
    let config = parse_macro_input!(args as ModelConfig);
    let input = parse_macro_input!(input as DeriveInput);
    let result = runtime_path().and_then(|runtime| expand(config, input, runtime));
    result.unwrap_or_else(syn::Error::into_compile_error).into()
}

struct ModelConfig {
    table: LitStr,
    app: Option<LitStr>,
}

impl Parse for ModelConfig {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut table = None;
        let mut app = None;
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            let value: LitStr = input.parse()?;
            if value.value().trim().is_empty() || value.value().contains('\0') {
                return Err(syn::Error::new_spanned(
                    value,
                    "model options must be nonempty and contain no NUL characters",
                ));
            }
            let target = match key.to_string().as_str() {
                "table" => &mut table,
                "app" => &mut app,
                _ => return Err(syn::Error::new_spanned(key, "expected `table` or `app`")),
            };
            if target.replace(value).is_some() {
                return Err(syn::Error::new_spanned(key, "duplicate model option"));
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Self {
            table: table.ok_or_else(|| input.error("missing `table = \"table_name\"`"))?,
            app,
        })
    }
}

fn runtime_path() -> syn::Result<TokenStream2> {
    match crate_name("djorm") {
        // An integration test in the djorm package is a separate crate too.
        // `extern crate self as djorm` in the library supports its own expansions.
        Ok(FoundCrate::Itself) => Ok(quote!(::djorm)),
        Ok(FoundCrate::Name(name)) => {
            let name = Ident::new(&name, Span::call_site());
            Ok(quote!(::#name))
        }
        Err(error) => Err(syn::Error::new(Span::call_site(), error.to_string())),
    }
}

fn expand(
    config: ModelConfig,
    input: DeriveInput,
    runtime: TokenStream2,
) -> syn::Result<TokenStream2> {
    if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new_spanned(
            input.generics,
            "database models cannot be generic",
        ));
    }
    let name = input.ident;
    let rust_name = name.to_string();
    let rust_name = rust_name.strip_prefix("r#").unwrap_or(&rust_name);
    let model_name = LitStr::new(rust_name, name.span());
    let module = syn::parse_str::<Ident>(&rust_name.to_snake_case())
        .or_else(|_| syn::parse_str::<Ident>(&format!("r#{}", rust_name.to_snake_case())))?;
    let visibility = input.vis;
    let table = config.table;
    let app = match config.app {
        Some(app) => quote!(#app),
        None => quote!(#runtime::__private::app_label(module_path!())),
    };
    let named = match input.data {
        Data::Struct(data) => match data.fields {
            Fields::Named(named) => named,
            _ => {
                return Err(syn::Error::new_spanned(
                    name,
                    "models require a struct with named fields",
                ))
            }
        },
        _ => {
            return Err(syn::Error::new_spanned(
                name,
                "#[model] only supports structs",
            ))
        }
    };
    let mut fields: Vec<_> = named.named.into_iter().collect();
    let mut options: Vec<_> = fields
        .iter_mut()
        .map(field_options)
        .collect::<syn::Result<_>>()?;
    let primary_keys = options.iter().filter(|options| options.primary_key).count();
    if primary_keys > 1 {
        return Err(syn::Error::new_spanned(
            name,
            "this first version supports one primary key per model",
        ));
    }
    if primary_keys == 0 {
        if let Some(index) = fields.iter().zip(&options).position(|(field, options)| {
            field.ident.as_ref().is_some_and(|ident| ident == "id") && !options.ignored
        }) {
            options[index].primary_key = true;
        } else {
            if fields
                .iter()
                .any(|field| field.ident.as_ref().is_some_and(|ident| ident == "id"))
            {
                return Err(syn::Error::new_spanned(
                    name,
                    "an ignored `id` field conflicts with the automatic primary key",
                ));
            }
            fields.insert(0, parse_quote!(pub id: i64));
            options.insert(
                0,
                FieldOptions {
                    primary_key: true,
                    ..FieldOptions::default()
                },
            );
        }
    }

    let mut definitions = Vec::new();
    let mut relations = Vec::new();
    let mut decoded_values = Vec::new();
    let mut restored_fields = Vec::new();
    let mut presence = None;
    let many_to_many: Vec<_> = input
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("many_to_many"))
        .map(|attr| {
            attr.parse_args::<ManyToMany>()
                .map(|spec| spec.tokens(&runtime))
        })
        .collect::<syn::Result<_>>()?;
    for (field, options) in fields.iter_mut().zip(&options) {
        let ident = field.ident.as_ref().expect("named struct field");
        let name = ident.to_string();
        let name = name.strip_prefix("r#").unwrap_or(&name);
        let field_name = LitStr::new(name, ident.span());
        let column = options
            .column_variant
            .clone()
            .unwrap_or_else(|| format_ident!("{}", name.to_upper_camel_case()));
        let primary_key = options.primary_key;
        let auto_increment = primary_key
            && options
                .auto_increment
                .unwrap_or_else(|| is_integer(&field.ty));
        if primary_key {
            if options.ignored || options.nullable || type_name(&field.ty) == Some("Option") {
                return Err(syn::Error::new_spanned(
                    field,
                    "primary keys cannot be ignored or nullable",
                ));
            }
            field
                .attrs
                .push(parse_quote!(#[sea_orm(primary_key, auto_increment = #auto_increment)]));
        } else if options.auto_increment.is_some() {
            return Err(syn::Error::new_spanned(
                field,
                "auto_increment requires a primary key",
            ));
        }
        if !options.ignored {
            definitions.push(quote! {
                #runtime::Field::from_column(#field_name, Column::#column, #primary_key, #auto_increment)
            });
        }
        if let Some(relation) = &options.foreign_key {
            if options.ignored {
                return Err(syn::Error::new_spanned(
                    field,
                    "foreign keys cannot be ignored",
                ));
            }
            relations.push(relation.tokens(&field_name, &runtime)?);
        }
        // The SeaORM model lives one module deeper than its declaration.
        // Preserve access from the declaring module and relative type paths.
        if matches!(field.vis, syn::Visibility::Inherited) {
            field.vis = parse_quote!(pub(super));
        } else if let syn::Visibility::Restricted(visibility) = &mut field.vis {
            if relative_path(&mut visibility.path) {
                visibility.in_token = Some(Default::default());
            }
        }
        RelativePaths.visit_type_mut(&mut field.ty);
        let ident = field.ident.as_ref().expect("named struct field");
        let ty = &field.ty;
        if options.ignored {
            restored_fields.push(quote!(#ident: ::std::default::Default::default()));
        } else {
            let index = decoded_values.len();
            decoded_values.push(quote!(row.try_get::<#ty>("", &columns[#index])?.into()));
            restored_fields.push(quote!(#ident: record.try_get::<#ty>(#field_name)?));
            if primary_key {
                presence = Some(quote! {
                    let key: Option<#ty> = row.try_get("", &columns[#index])?;
                    if key.is_none() { return Ok(None); }
                });
            }
        }
    }

    let gates: Vec<_> = input
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .collect();
    let attributes = model_attributes(&input.attrs)?;
    Ok(quote! {
        #(#gates)*
        #visibility mod #module {
            #[allow(unused_imports)]
            use super::*;
            use #runtime::sea_orm;
            #[allow(unused_imports)]
            use sea_orm::entity::prelude::*;

            #(#attributes)*
            #[derive(Clone, Debug, PartialEq, sea_orm::DeriveEntityModel)]
            #[sea_orm(table_name = #table)]
            pub struct Model {
                #(#fields),*
            }

            #[derive(Copy, Clone, Debug, sea_orm::EnumIter, sea_orm::DeriveRelation)]
            pub enum Relation {}

            impl sea_orm::ActiveModelBehavior for ActiveModel {}

            impl #runtime::RegisteredModel for Model {
                fn model() -> #runtime::Model {
                    static DEFINITION: ::std::sync::OnceLock<#runtime::__private::ModelDefinition> =
                        ::std::sync::OnceLock::new();
                    #runtime::Model::from_definition(DEFINITION.get_or_init(|| {
                        #runtime::__private::ModelDefinition::new::<Self>(
                            #app, #model_name, module_path!(),
                            vec![#(#definitions),*], vec![#(#relations),*], vec![#(#many_to_many),*]
                        )
                    }))
                }

                fn decode(
                    row: &sea_orm::QueryResult, columns: &[String],
                ) -> Result<Option<#runtime::Record>, sea_orm::DbErr> {
                    if columns.len() != <Self as #runtime::RegisteredModel>::model().fields().len() {
                        return Err(sea_orm::DbErr::Custom("model decoder column count mismatch".into()));
                    }
                    #presence
                    let values: Vec<sea_orm::Value> = vec![#(#decoded_values),*];
                    Ok(Some(#runtime::Record::from_values(
                        <Self as #runtime::RegisteredModel>::model(), values,
                    )))
                }

                fn from_record(record: &#runtime::Record) -> Result<Self, sea_orm::DbErr> {
                    Ok(Self { #(#restored_fields),* })
                }
            }

            impl Model {
                pub fn metadata() -> #runtime::Model {
                    <Self as #runtime::RegisteredModel>::model()
                }

                pub fn objects() -> #runtime::Manager<Self> {
                    #runtime::Manager::new()
                }
            }

            #runtime::__private::inventory::submit! {
                #runtime::__private::ModelRegistration::new(<Model as #runtime::RegisteredModel>::model)
            }
        }

        #(#gates)*
        #visibility use #module::Model as #name;
    })
}

#[derive(Default)]
struct FieldOptions {
    primary_key: bool,
    auto_increment: Option<bool>,
    ignored: bool,
    nullable: bool,
    column_variant: Option<Ident>,
    foreign_key: Option<ForeignKey>,
}

fn field_options(field: &mut Field) -> syn::Result<FieldOptions> {
    let mut options = FieldOptions::default();
    let mut attributes = Vec::new();
    let mut max_length = None;
    for attribute in std::mem::take(&mut field.attrs) {
        if attribute.path().is_ident("foreign_key") || attribute.path().is_ident("one_to_one") {
            if options.foreign_key.is_some() {
                return Err(syn::Error::new_spanned(
                    attribute,
                    "only one relation declaration is allowed per field",
                ));
            }
            let mut relation: ForeignKey = attribute.parse_args()?;
            relation.one_to_one = attribute.path().is_ident("one_to_one");
            if relation.one_to_one {
                attributes.push(parse_quote!(#[sea_orm(unique)]));
            }
            options.foreign_key = Some(relation);
        } else if attribute.path().is_ident("primary_key") {
            if options.primary_key {
                return Err(syn::Error::new_spanned(attribute, "duplicate primary_key"));
            }
            options.primary_key = true;
            if let Meta::List(_) = &attribute.meta {
                attribute.parse_nested_meta(|meta| {
                    if !meta.path.is_ident("auto_increment") {
                        return Err(meta.error("expected `auto_increment = true/false`"));
                    }
                    let value: LitBool = meta.value()?.parse()?;
                    if options.auto_increment.replace(value.value).is_some() {
                        return Err(meta.error("duplicate auto_increment"));
                    }
                    Ok(())
                })?;
            } else {
                attribute.meta.require_path_only()?;
            }
        } else if attribute.path().is_ident("max_length") {
            let length: LitInt = attribute.parse_args()?;
            let length = length.base10_parse::<u32>()?;
            if length == 0 || max_length.replace(length).is_some() {
                return Err(syn::Error::new_spanned(
                    attribute,
                    "max_length must be positive and specified once",
                ));
            }
            let column_type = LitStr::new(
                &format!("String(StringLen::N({length}))"),
                Span::call_site(),
            );
            attributes.push(parse_quote!(#[sea_orm(column_type = #column_type)]));
        } else if attribute.path().is_ident("unique") {
            attribute.meta.require_path_only()?;
            attributes.push(parse_quote!(#[sea_orm(unique)]));
        } else if attribute.path().is_ident("sea_orm") {
            // Preserve native SeaORM options, while keeping PK metadata and the
            // automatic-id decision consistent with what SeaORM will generate.
            let metas =
                attribute.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
            let mut remaining = Vec::new();
            for meta in metas {
                if meta.path().is_ident("primary_key") {
                    meta.require_path_only()?;
                    if options.primary_key {
                        return Err(syn::Error::new_spanned(meta, "duplicate primary_key"));
                    }
                    options.primary_key = true;
                } else if meta.path().is_ident("auto_increment") {
                    let value = bool_value(&meta)?;
                    if options.auto_increment.replace(value).is_some() {
                        return Err(syn::Error::new_spanned(meta, "duplicate auto_increment"));
                    }
                } else {
                    if meta.path().is_ident("ignore") {
                        meta.require_path_only()?;
                        options.ignored = true;
                    } else if meta.path().is_ident("nullable") {
                        meta.require_path_only()?;
                        options.nullable = true;
                    } else if meta.path().is_ident("enum_name") {
                        let value = string_value(&meta)?;
                        options.column_variant = Some(value.parse()?);
                    }
                    remaining.push(meta);
                }
            }
            if !remaining.is_empty() {
                attributes.push(parse_quote!(#[sea_orm(#(#remaining),*)]));
            }
        } else if attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr") {
            return Err(syn::Error::new_spanned(
                attribute,
                "conditional fields are not supported yet; conditionally compile the whole model",
            ));
        } else {
            attributes.push(attribute);
        }
    }
    if max_length.is_some() && !is_string(&field.ty) {
        return Err(syn::Error::new_spanned(
            &field.ty,
            "max_length requires String or Option<String>",
        ));
    }
    field.attrs = attributes;
    Ok(options)
}

fn model_attributes(attributes: &[Attribute]) -> syn::Result<Vec<Attribute>> {
    let mut result = Vec::new();
    for attribute in attributes {
        if attribute.path().is_ident("derive") {
            let paths =
                attribute.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)?;
            let extra: Vec<_> = paths
                .into_iter()
                .filter(|path| {
                    !path.is_ident("Clone")
                        && !path.is_ident("Debug")
                        && !path.is_ident("PartialEq")
                })
                .collect();
            if !extra.is_empty() {
                result.push(parse_quote!(#[derive(#(#extra),*)]));
            }
        } else if attribute.path().is_ident("sea_orm") || attribute.path().is_ident("cfg_attr") {
            return Err(syn::Error::new_spanned(attribute, "use #[model(table = \"...\", app = \"...\")] for model options; cfg_attr on a model is not supported yet"));
        } else if !attribute.path().is_ident("cfg") && !attribute.path().is_ident("many_to_many") {
            result.push(attribute.clone());
        }
    }
    Ok(result)
}

fn bool_value(meta: &Meta) -> syn::Result<bool> {
    if let Meta::NameValue(value) = meta {
        if let Expr::Lit(value) = &value.value {
            if let Lit::Bool(value) = &value.lit {
                return Ok(value.value);
            }
        }
    }
    Err(syn::Error::new_spanned(meta, "expected a boolean"))
}

fn string_value(meta: &Meta) -> syn::Result<LitStr> {
    if let Meta::NameValue(value) = meta {
        if let Expr::Lit(value) = &value.value {
            if let Lit::Str(value) = &value.lit {
                return Ok(value.clone());
            }
        }
    }
    Err(syn::Error::new_spanned(meta, "expected a string"))
}

fn type_name(ty: &Type) -> Option<&str> {
    // Ident's string representation is allocated, so use exact comparisons in
    // helpers instead of returning a borrowed rendering of a syn::Ident.
    if let Type::Path(ty) = ty {
        let ident = &ty.path.segments.last()?.ident;
        for name in [
            "Option", "String", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64",
        ] {
            if ident == name {
                return Some(name);
            }
        }
    }
    None
}

fn is_integer(ty: &Type) -> bool {
    matches!(
        type_name(ty),
        Some("i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64")
    )
}

fn is_string(ty: &Type) -> bool {
    if type_name(ty) == Some("String") {
        return true;
    }
    if type_name(ty) == Some("Option") {
        if let Type::Path(ty) = ty {
            if let Some(segment) = ty.path.segments.last() {
                if let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments {
                    if let Some(syn::GenericArgument::Type(inner)) = arguments.args.first() {
                        return type_name(inner) == Some("String");
                    }
                }
            }
        }
    }
    false
}

struct RelativePaths;

impl VisitMut for RelativePaths {
    fn visit_path_mut(&mut self, path: &mut Path) {
        visit_mut::visit_path_mut(self, path);
        relative_path(path);
    }
}

fn relative_path(path: &mut Path) -> bool {
    if path.leading_colon.is_some() {
        return false;
    }
    if let Some(first) = path.segments.first_mut() {
        if first.ident == "self" {
            first.ident = Ident::new("super", first.ident.span());
            return true;
        }
        if first.ident == "super" {
            path.segments.insert(0, parse_quote!(super));
            return true;
        }
    }
    false
}
