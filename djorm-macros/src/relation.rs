use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::visit_mut::VisitMut;
use syn::{Ident, LitStr, Path, Token};

use super::RelativePaths;

pub(crate) struct ForeignKey {
    target: Target,
    name: Option<LitStr>,
    to_field: Option<LitStr>,
    related_name: Option<LitStr>,
    pub one_to_one: bool,
}

enum Target {
    Label(LitStr),
    Typed(Path),
}

impl Target {
    fn tokens(&self, runtime: &TokenStream) -> TokenStream {
        match self {
            Self::Label(label) => quote!(#runtime::__private::RelationTarget::Label(#label)),
            Self::Typed(path) => {
                let mut path = path.clone();
                RelativePaths.visit_path_mut(&mut path);
                quote!(#runtime::__private::RelationTarget::Typed(<#path as #runtime::RegisteredModel>::model))
            }
        }
    }
}

impl Parse for Target {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.peek(LitStr) {
            let label: LitStr = input.parse()?;
            let text = label.value();
            let parts: Vec<_> = text.split('.').collect();
            if parts.len() > 2
                || parts
                    .iter()
                    .any(|part| part.is_empty() || part.trim() != *part || part.contains('\0'))
            {
                return Err(syn::Error::new_spanned(
                    label,
                    "expected a model label like \"user.User\", \"User\", or \"self\"",
                ));
            }
            Ok(Self::Label(label))
        } else {
            Ok(Self::Typed(input.parse()?))
        }
    }
}

impl Parse for ForeignKey {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let target = input.parse()?;
        let mut result = Self {
            target,
            name: None,
            to_field: None,
            related_name: None,
            one_to_one: false,
        };
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let option: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            let value: LitStr = input.parse()?;
            let key = option.to_string();
            let slot = match key.as_str() {
                "name" => &mut result.name,
                "to_field" => &mut result.to_field,
                "related_name" => &mut result.related_name,
                _ => {
                    return Err(syn::Error::new_spanned(
                        option,
                        "expected name, to_field, or related_name",
                    ))
                }
            };
            let text = value.value();
            if text.is_empty()
                || text.contains('\0')
                || text.trim() != text
                || (key != "to_field" && text.contains("__"))
                || (key != "related_name" && text == "+")
            {
                return Err(syn::Error::new_spanned(
                    value,
                    "invalid relation option value",
                ));
            }
            if slot.replace(value).is_some() {
                return Err(syn::Error::new_spanned(option, "duplicate relation option"));
            }
        }
        Ok(result)
    }
}

impl ForeignKey {
    pub fn tokens(&self, field: &LitStr, runtime: &TokenStream) -> syn::Result<TokenStream> {
        let field_name = field.value();
        let inferred = field_name.strip_suffix("_id").unwrap_or(&field_name);
        let name = self
            .name
            .clone()
            .unwrap_or_else(|| LitStr::new(inferred, field.span()));
        if name.value().is_empty() || name.value().contains("__") {
            return Err(syn::Error::new_spanned(
                name,
                "relation names must be nonempty and cannot contain __",
            ));
        }
        let target = self.target.tokens(runtime);
        let to_field = self
            .to_field
            .as_ref()
            .map_or_else(|| quote!(None), |field| quote!(Some(#field)));
        let related_name = self
            .related_name
            .as_ref()
            .map_or_else(|| quote!(None), |name| quote!(Some(#name)));
        let one_to_one = self.one_to_one;
        Ok(quote! {
            #runtime::__private::RelationSpec {
                name: #name, target: #target, field: #field, to_field: #to_field,
                related_name: #related_name, one_to_one: #one_to_one,
            }
        })
    }
}

pub(crate) struct ManyToMany {
    target: Target,
    through: Target,
    name: LitStr,
    from_field: LitStr,
    to_field: LitStr,
    related_name: Option<LitStr>,
}

impl Parse for ManyToMany {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let target = input.parse()?;
        let (mut through, mut name, mut from_field, mut to_field, mut related_name) =
            (None, None, None, None, None);
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let option: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            if option == "through" {
                if through.replace(input.parse::<Target>()?).is_some() {
                    return Err(syn::Error::new_spanned(option, "duplicate through"));
                }
                continue;
            }
            let value: LitStr = input.parse()?;
            let text = value.value();
            if text.is_empty()
                || text.trim() != text
                || text.contains('\0')
                || text.contains("__")
                || (text == "+" && option != "related_name")
            {
                return Err(syn::Error::new_spanned(
                    value,
                    "invalid many_to_many option value",
                ));
            }
            let slot = match option.to_string().as_str() {
                "name" => &mut name,
                "from_field" => &mut from_field,
                "to_field" => &mut to_field,
                "related_name" => &mut related_name,
                _ => {
                    return Err(syn::Error::new_spanned(
                        option,
                        "expected name, through, from_field, to_field, or related_name",
                    ))
                }
            };
            if slot.replace(value).is_some() {
                return Err(syn::Error::new_spanned(
                    option,
                    "duplicate many_to_many option",
                ));
            }
        }
        Ok(Self {
            target,
            through: through.ok_or_else(|| input.error("many_to_many requires through"))?,
            name: name.ok_or_else(|| input.error("many_to_many requires name"))?,
            from_field: from_field
                .ok_or_else(|| input.error("many_to_many requires from_field"))?,
            to_field: to_field.ok_or_else(|| input.error("many_to_many requires to_field"))?,
            related_name,
        })
    }
}

impl ManyToMany {
    pub fn tokens(&self, runtime: &TokenStream) -> TokenStream {
        let target = self.target.tokens(runtime);
        let through = self.through.tokens(runtime);
        let (name, from, to) = (&self.name, &self.from_field, &self.to_field);
        let related_name = self
            .related_name
            .as_ref()
            .map_or_else(|| quote!(None), |value| quote!(Some(#value)));
        quote!(#runtime::__private::ManyToManySpec {
            name: #name, target: #target, through: #through, from_field: #from,
            to_field: #to, related_name: #related_name,
        })
    }
}
