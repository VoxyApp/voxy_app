//! `#[derive(DbToDomain)]` — генерация `From<Db> for Domain`.

use proc_macro2::TokenStream;
use quote::quote;
use syn::punctuated::Punctuated;
use syn::{Data, DeriveInput, Fields, Ident, LitStr, Result, Token};

/// Спецификация поля домена.
struct DomainField {
    /// Имя поля в БД-структуре.
    db_field: Ident,
    /// Имя поля в домене (по умолчанию — совпадает с `db_field`).
    domain_field: Ident,
    /// Если `Some(path)` — генерируется `path(db.field)`.
    /// Если `None` — генерируется `db.field` (через `Into`/identity).
    convert: Option<syn::Path>,
}

/// Парсит `#[domain(...)]` на структуре — возвращает имя доменного типа.
fn parse_domain_type(input: &DeriveInput) -> Result<syn::Path> {
    for attr in &input.attrs {
        if attr.path().is_ident("domain") {
            let path: syn::Path = attr.parse_args()?;
            return Ok(path);
        }
    }
    Err(syn::Error::new_spanned(
        input,
        "missing #[domain(SomeType)] attribute on struct",
    ))
}

/// Парсит `#[domain]` / `#[domain(convert = "...", rename = "...")]` на поле.
/// Возвращает `None`, если атрибута нет.
fn parse_domain_field(field: &syn::Field) -> Result<Option<(Option<syn::Path>, Option<Ident>)>> {
    for attr in &field.attrs {
        if !attr.path().is_ident("domain") {
            continue;
        }

        // Голый #[domain] без аргументов
        if matches!(attr.meta, syn::Meta::Path(_)) {
            return Ok(Some((None, None)));
        }

        let mut convert: Option<syn::Path> = None;
        let mut rename: Option<Ident> = None;

        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("convert") {
                let lit: LitStr = meta.value()?.parse()?;
                convert = Some(lit.parse()?);
                Ok(())
            } else if meta.path.is_ident("rename") {
                let lit: LitStr = meta.value()?.parse()?;
                rename = Some(Ident::new(&lit.value(), lit.span()));
                Ok(())
            } else {
                Err(meta.error("unknown #[domain(...)] flag; expected `convert` or `rename`"))
            }
        })?;

        return Ok(Some((convert, rename)));
    }

    Ok(None)
}

pub fn expand(input: DeriveInput) -> Result<TokenStream> {
    let db_ident = input.ident.clone();
    let domain_path = parse_domain_type(&input)?;

    let data = match &input.data {
        Data::Struct(s) => s,
        _ => {
            return Err(syn::Error::new_spanned(
                &input,
                "DbToDomain requires a struct",
            ))
        }
    };

    let named = match &data.fields {
        Fields::Named(n) => n,
        _ => {
            return Err(syn::Error::new_spanned(
                &input,
                "DbToDomain requires named fields",
            ))
        }
    };

    // Собираем поля домена
    let mut domain_fields: Vec<DomainField> = Vec::new();
    for field in &named.named {
        let db_field = field.ident.clone().expect("named field");
        if let Some((convert, rename)) = parse_domain_field(field)? {
            domain_fields.push(DomainField {
                domain_field: rename.unwrap_or_else(|| db_field.clone()),
                db_field,
                convert,
            });
        }
    }

    if domain_fields.is_empty() {
        return Err(syn::Error::new_spanned(
            &input,
            "no fields marked with #[domain]; nothing to convert",
        ));
    }

    // Тело From<Db> for Domain
    let field_inits = domain_fields.iter().map(|f| {
        let domain_field = &f.domain_field;
        let db_field = &f.db_field;

        match &f.convert {
            Some(path) => quote! { #domain_field: #path(db.#db_field) },
            None => quote! { #domain_field: db.#db_field.into() },
        }
    });

    Ok(quote! {
        impl From<#db_ident> for #domain_path {
            fn from(db: #db_ident) -> Self {
                #domain_path {
                    #(#field_inits),*
                }
            }
        }

        impl #db_ident {
            /// Клонирует и конвертирует в домен.
            pub fn as_domain(&self) -> #domain_path {
                self.clone().into()
            }

            /// Поглощает и конвертирует в домен.
            pub fn into_domain(self) -> #domain_path {
                self.into()
            }
        }
    })
}
