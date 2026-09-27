use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Ident, Result};

use crate::attrs::{
    parse_db_type, parse_field_returning, parse_index_kind, parse_no_accessor, parse_sqlx_type,
    IndexKind, RepoAttrs,
};

pub struct FieldInfo {
    pub rust_name: Ident,
    pub rust_type: syn::Type,
    pub column_name: String,
    pub sqlx_type: Option<String>,
    pub index_kind: Option<IndexKind>,
    pub returning: bool,
    pub db_type: Option<syn::Path>,
    pub db_type_safe: bool,
    pub no_accessor: bool,
}

impl FieldInfo {
    pub fn bind_expr(&self) -> TokenStream {
        let name = &self.rust_name;
        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &item.#name },
            TypeKind::OptString => quote! { item.#name.as_deref() },
            TypeKind::Copy => quote! { item.#name },
            TypeKind::Ref => quote! { &item.#name },
        }
    }

    /// Expression для binding: `.as_db()` если `#[db_type]`, иначе — обычный.
    pub fn db_bind_expr_param(&self) -> TokenStream {
        if self.db_type.is_none() {
            return self.bind_expr_param();
        }

        let name = &self.rust_name;

        match classify_type(&self.rust_type) {
            TypeKind::String | TypeKind::OptString => self.bind_expr_param(),
            _ => quote! { ::lib_sqlx::AsDb::as_db(#name) },
        }
    }

    pub fn bind_expr_param(&self) -> TokenStream {
        let name = &self.rust_name;
        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &#name },
            TypeKind::OptString => quote! { #name.as_deref() },
            TypeKind::Copy => quote! { #name },
            TypeKind::Ref => quote! { &#name },
        }
    }

    pub fn param_type(&self) -> TokenStream {
        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &str },
            TypeKind::OptString => quote! { Option<&str> },
            _ => {
                let ty = &self.rust_type;
                quote! { #ty }
            }
        }
    }

    /// Тип параметра в публичном API: доменный, если `#[db_type]`, иначе — обычный.
    pub fn public_param_type(&self) -> TokenStream {
        if let Some(db_type) = &self.db_type {
            if Self::is_option_type(&self.rust_type) {
                return quote! { Option<#db_type> };
            }
            return quote! { #db_type };
        }
        self.param_type()
    }

    /// Нативный (БД) тип для `RETURNING`.
    pub fn raw_returning_type(&self) -> TokenStream {
        let ty = &self.rust_type;
        quote! { #ty }
    }

    /// Доменный тип для возврата из `insert` и для акцессора.
    pub fn returning_type(&self) -> TokenStream {
        if let Some(db_type) = &self.db_type {
            if Self::is_option_type(&self.rust_type) {
                return quote! { Option<#db_type> };
            }
            return quote! { #db_type };
        }
        let ty = &self.rust_type;
        quote! { #ty }
    }

    pub fn is_option_type(ty: &syn::Type) -> bool {
        if let syn::Type::Path(p) = ty {
            if let Some(seg) = p.path.segments.last() {
                return seg.ident == "Option";
            }
        }
        false
    }
}

pub enum TypeKind {
    String,
    OptString,
    Copy,
    Ref,
}

pub fn classify_type(ty: &syn::Type) -> TypeKind {
    let path = match ty {
        syn::Type::Path(p) => &p.path,
        syn::Type::Reference(r) => return classify_type(&r.elem),
        _ => return TypeKind::Ref,
    };

    let last = match path.segments.last() {
        Some(s) => s,
        None => return TypeKind::Ref,
    };
    let name = last.ident.to_string();

    match name.as_str() {
        "String" => TypeKind::String,
        "Option" => {
            if let syn::PathArguments::AngleBracketed(args) = &last.arguments {
                if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                    if is_string_type(inner) {
                        return TypeKind::OptString;
                    }
                    if is_copy_type(inner) {
                        return TypeKind::Copy;
                    }
                }
            }
            TypeKind::Ref
        }
        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "bool" | "Uuid"
        | "DateTime" => TypeKind::Copy,
        _ => TypeKind::Ref,
    }
}

fn is_string_type(ty: &syn::Type) -> bool {
    if let syn::Type::Path(p) = ty {
        if let Some(seg) = p.path.segments.last() {
            return seg.ident == "String";
        }
    }
    false
}

fn is_copy_type(ty: &syn::Type) -> bool {
    if let syn::Type::Path(p) = ty {
        if let Some(seg) = p.path.segments.last() {
            let name = seg.ident.to_string();
            return matches!(
                name.as_str(),
                "i8" | "i16"
                    | "i32"
                    | "i64"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "bool"
                    | "Uuid"
                    | "DateTime"
            );
        }
    }
    false
}

pub struct CollectedFields {
    pub fields: Vec<FieldInfo>,
    pub pk_indices: Vec<usize>,
}

pub fn collect(input: &DeriveInput, attrs: &RepoAttrs) -> Result<CollectedFields> {
    let data = match &input.data {
        Data::Struct(s) => s,
        _ => {
            return Err(syn::Error::new_spanned(
                input,
                "Repo can only be derived for structs",
            ))
        }
    };

    let named = match &data.fields {
        Fields::Named(n) => n,
        _ => return Err(syn::Error::new_spanned(input, "Repo requires named fields")),
    };

    let mut fields = Vec::with_capacity(named.named.len());
    let mut name_to_index: std::collections::HashMap<String, usize> = Default::default();

    for (i, field) in named.named.iter().enumerate() {
        let rust_name = field.ident.clone().expect("named field");
        let column_name = rust_name.to_string();
        let sqlx_type = parse_sqlx_type(&field.attrs)?;
        let index_kind = parse_index_kind(&field.attrs)?;
        let returning = parse_field_returning(&field.attrs)?;
        let (db_type, db_type_safe) = match parse_db_type(&field.attrs)? {
            Some(attr) => (Some(attr.path), attr.safe),
            None => (None, false),
        };
        let no_accessor = parse_no_accessor(&field.attrs);

        name_to_index.insert(column_name.clone(), i);

        fields.push(FieldInfo {
            rust_name,
            rust_type: field.ty.clone(),
            column_name,
            sqlx_type,
            index_kind,
            returning,
            db_type,
            db_type_safe,
            no_accessor,
        });
    }

    if attrs.partial {
        for f in &fields {
            if f.returning {
                return Err(syn::Error::new_spanned(
                    &f.rust_name,
                    "#[repo(returning)] cannot be used on #[repo(partial)] struct (no insert)",
                ));
            }
        }
    }

    let mut pk_indices = Vec::with_capacity(attrs.pk.len());
    for pk_name in &attrs.pk {
        let name = pk_name.to_string();
        let idx = name_to_index.get(&name).copied().ok_or_else(|| {
            syn::Error::new_spanned(
                pk_name,
                format!("#[pk(...)] references unknown field `{}`", name),
            )
        })?;
        pk_indices.push(idx);
    }

    if pk_indices.len() > 1 {
        let first = pk_indices[0];
        if fields[first].returning {
            return Err(syn::Error::new_spanned(
                &fields[first].rust_name,
                "the first PK component cannot be #[repo(returning)] for composite PK",
            ));
        }
    }

    Ok(CollectedFields { fields, pk_indices })
}
