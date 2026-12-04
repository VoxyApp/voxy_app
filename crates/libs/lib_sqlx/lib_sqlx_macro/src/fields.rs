//! Разбор полей структуры в `FieldInfo` и методы классификации типов.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Ident, Result};

use crate::attrs::{
    parse_db_type, parse_domain_field, parse_field_repo_attrs, parse_index_kind, parse_no_accessor,
    parse_sqlx_type, IndexKind, RepoAttrs,
};

pub struct FieldInfo {
    pub rust_name: Ident,
    pub rust_type: syn::Type,
    pub column_name: String,
    pub sqlx_type: Option<String>,
    pub index_kind: Option<IndexKind>,

    // --- insert/update проекции ---
    pub returning: bool,
    pub insert_skip: bool,
    pub update_skip: bool,

    // --- доменный тип ---
    pub db_type: Option<syn::Path>,
    pub db_type_safe: bool,
    pub db_type_uuid: bool,
    pub no_accessor: bool,

    // --- домен (select) ---
    /// `#[domain]` — поле участвует в доменной проекции.
    pub domain: bool,
    /// `#[domain(convert = "...")]` — пост-обработка поверх `db_type`.
    pub domain_convert: Option<syn::Path>,
    /// `#[domain(rename = "...")]` — имя поля в домене.
    pub domain_rename: Option<Ident>,
}

impl FieldInfo {
    // =============================================================
    // Методы, управляющие составом проекций
    // =============================================================

    #[inline]
    pub fn is_insertable(&self) -> bool {
        !self.returning && !self.insert_skip
    }

    #[inline]
    pub fn is_in_update_model(&self, is_pk: bool) -> bool {
        if is_pk {
            return true;
        }
        !self.returning && !self.update_skip
    }

    #[inline]
    pub fn is_set_clause(&self, is_pk: bool) -> bool {
        !is_pk && !self.returning && !self.update_skip
    }

    // =============================================================
    // Домен
    // =============================================================

    /// Выражение для инициализации доменного поля из `db.field`.
    ///
    /// Порядок: `db.field → db_type → convert`.
    pub fn domain_field_expr(&self) -> TokenStream {
        let name = &self.rust_name;
        let source = quote! { db.#name };

        // Шаг 1: применить db_type, если есть.
        let after_db_type = if self.db_type_uuid {
            quote! { ::lib_sqlx::FromDb::from_db(sqlx::types::Uuid::from_bytes(#source)) }
        } else if self.db_type.is_some() {
            if self.db_type_safe {
                if Self::is_option_type(&self.rust_type) {
                    quote! {
                        (#source).map(|v| ::lib_sqlx::TryFromDb::try_from_db(v).unwrap_or_default())
                    }
                } else {
                    quote! {
                        ::lib_sqlx::TryFromDb::try_from_db(#source).unwrap_or_default()
                    }
                }
            } else {
                quote! { ::lib_sqlx::FromDb::from_db(#source) }
            }
        } else {
            source
        };

        // Шаг 2: применить convert, если есть (поверх db_type).
        if let Some(convert) = &self.domain_convert {
            quote! { #convert(#after_db_type) }
        } else {
            after_db_type
        }
    }

    // =============================================================
    // Биндинги (без изменений)
    // =============================================================

    pub fn db_bind_expr_new(&self) -> TokenStream {
        let name = &self.rust_name;
        let kind = classify_type(&self.rust_type);

        if self.db_type_uuid {
            return quote! { &<sqlx::types::Uuid as ::core::convert::From<_>>::from(item.#name).into_bytes()[..] };
        }
        if self.db_type.is_some() {
            return match kind {
                TypeKind::Array => {
                    let ty = &self.rust_type;
                    quote! { &<_ as ::lib_sqlx::AsDb<#ty>>::as_db(item.#name)[..] }
                }
                _ => quote! { ::lib_sqlx::AsDb::as_db(item.#name) },
            };
        }

        match kind {
            TypeKind::String => quote! { item.#name },
            TypeKind::OptString => quote! { item.#name },
            TypeKind::Vec => quote! { item.#name },
            TypeKind::Option => quote! { item.#name },
            TypeKind::Array => quote! { &item.#name[..] },
            TypeKind::Copy => quote! { item.#name },
            TypeKind::Ref => quote! { &item.#name },
        }
    }

    pub fn db_bind_expr_update(&self) -> TokenStream {
        self.db_bind_expr_new()
    }

    pub fn db_bind_expr_param(&self) -> TokenStream {
        if self.db_type_uuid {
            let name = &self.rust_name;
            return quote! { &<sqlx::types::Uuid as ::core::convert::From<_>>::from(#name).into_bytes()[..] };
        }
        if self.db_type.is_none() {
            return self.bind_expr_param();
        }
        let name = &self.rust_name;
        let kind = classify_type(&self.rust_type);
        match kind {
            TypeKind::String | TypeKind::OptString | TypeKind::Vec => self.bind_expr_param(),
            TypeKind::Array => {
                let ty = &self.rust_type;
                quote! { &<_ as ::lib_sqlx::AsDb<#ty>>::as_db(#name)[..] }
            }
            _ => quote! { ::lib_sqlx::AsDb::as_db(#name) },
        }
    }

    pub fn bind_expr_param(&self) -> TokenStream {
        let name = &self.rust_name;
        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &#name },
            TypeKind::OptString => quote! { #name.as_deref() },
            TypeKind::Vec => quote! { &#name },
            TypeKind::Option => quote! { #name },
            TypeKind::Array => quote! { &#name[..] },
            TypeKind::Copy => quote! { #name },
            TypeKind::Ref => quote! { &#name },
        }
    }

    // =============================================================
    // Типы для сигнатур (без изменений)
    // =============================================================

    pub fn public_param_type(&self) -> TokenStream {
        if let Some(db_type) = &self.db_type {
            if Self::is_option_type(&self.rust_type) {
                return quote! { Option<#db_type> };
            }
            return quote! { #db_type };
        }
        self.param_type()
    }

    pub fn param_type(&self) -> TokenStream {
        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &str },
            TypeKind::OptString => quote! { Option<&str> },
            TypeKind::Vec => {
                let inner = vec_inner_type(&self.rust_type).expect("Vec<T>");
                quote! { &[#inner] }
            }
            _ => {
                let ty = &self.rust_type;
                quote! { #ty }
            }
        }
    }

    pub fn raw_returning_type(&self) -> TokenStream {
        let ty = &self.rust_type;
        quote! { #ty }
    }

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

    /// Insert parameter type for the fixed identity columns.
    /// The stored model keeps [u8; N]; SQLx SQLite binds borrowed slices, so the
    /// generated New* constructor takes &'a [u8] for scope/message_id.
    pub fn new_insert_param_type(&self, column: &str) -> TokenStream {
        if self.db_type.is_some() {
            return self.public_param_type();
        }
        if matches!(column, "scope" | "message_id") {
            return quote! { &'a [u8] };
        }
        self.model_field_type()
    }

    pub fn model_field_type(&self) -> TokenStream {
        if let Some(db_type) = &self.db_type {
            if Self::is_option_type(&self.rust_type) {
                return quote! { Option<#db_type> };
            }
            return quote! { #db_type };
        }

        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &'a str },
            TypeKind::OptString => quote! { Option<&'a str> },
            TypeKind::Vec => {
                let inner = vec_inner_type(&self.rust_type).expect("Vec<T>");
                quote! { &'a [#inner] }
            }
            TypeKind::Option => {
                if let Some(inner) = option_vec_inner_type(&self.rust_type) {
                    return quote! { Option<&'a [#inner]> };
                }
                let ty = &self.rust_type;
                quote! { #ty }
            }
            TypeKind::Array => {
                let ty = &self.rust_type;
                quote! { #ty }
            }
            TypeKind::Copy => {
                let ty = &self.rust_type;
                quote! { #ty }
            }
            TypeKind::Ref => {
                let ty = &self.rust_type;
                quote! { #ty }
            }
        }
    }

    pub fn model_field_borrows(&self) -> bool {
        if self.db_type.is_some() {
            return false;
        }
        matches!(
            classify_type(&self.rust_type),
            TypeKind::String | TypeKind::OptString | TypeKind::Vec
        ) || option_vec_inner_type(&self.rust_type).is_some()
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

// =============================================================
// Хелперы для генераторов
// =============================================================

pub fn insertable_fields(fields: &[FieldInfo]) -> Vec<&FieldInfo> {
    fields.iter().filter(|f| f.is_insertable()).collect()
}

pub fn updateable_fields<'a>(fields: &'a [FieldInfo], pk_indices: &[usize]) -> Vec<&'a FieldInfo> {
    let pk_set: std::collections::HashSet<usize> = pk_indices.iter().copied().collect();
    fields
        .iter()
        .enumerate()
        .filter(|(i, f)| f.is_in_update_model(pk_set.contains(i)))
        .map(|(_, f)| f)
        .collect()
}

pub fn needs_lifetime_for_insert(fields: &[FieldInfo]) -> bool {
    fields
        .iter()
        .filter(|f| f.is_insertable())
        .any(|f| f.model_field_borrows())
}

pub fn needs_lifetime_for_update(fields: &[FieldInfo], pk_indices: &[usize]) -> bool {
    let pk_set: std::collections::HashSet<usize> = pk_indices.iter().copied().collect();
    fields
        .iter()
        .enumerate()
        .filter(|(i, f)| f.is_in_update_model(pk_set.contains(i)))
        .any(|(_, f)| f.model_field_borrows())
}

pub fn domain_fields(fields: &[FieldInfo]) -> Vec<&FieldInfo> {
    fields.iter().filter(|f| f.domain).collect()
}

// =============================================================
// Классификация типов (без изменений)
// =============================================================

pub enum TypeKind {
    String,
    OptString,
    Option,
    Vec,
    Array,
    Copy,
    Ref,
}

pub fn classify_type(ty: &syn::Type) -> TypeKind {
    match ty {
        syn::Type::Array(_) => TypeKind::Array,
        syn::Type::Reference(r) => classify_type(&r.elem),
        syn::Type::Path(p) => {
            let last = match p.path.segments.last() {
                Some(s) => s,
                None => return TypeKind::Ref,
            };
            let name = last.ident.to_string();

            match name.as_str() {
                "String" => TypeKind::String,
                "FixedBlob" => TypeKind::Array,
                "Option" => {
                    if let syn::PathArguments::AngleBracketed(args) = &last.arguments {
                        if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                            if is_string_type(inner) {
                                return TypeKind::OptString;
                            }
                        }
                    }
                    TypeKind::Option
                }
                "Vec" => TypeKind::Vec,
                "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "bool" | "Uuid"
                | "DateTime" => TypeKind::Copy,
                _ => TypeKind::Ref,
            }
        }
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

fn vec_inner_type(ty: &syn::Type) -> Option<&syn::Type> {
    if let syn::Type::Path(p) = ty {
        if let Some(last) = p.path.segments.last() {
            if last.ident == "Vec" {
                if let syn::PathArguments::AngleBracketed(args) = &last.arguments {
                    if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                        return Some(inner);
                    }
                }
            }
        }
    }
    None
}

fn option_vec_inner_type(ty: &syn::Type) -> Option<&syn::Type> {
    if let syn::Type::Path(p) = ty {
        if let Some(last) = p.path.segments.last() {
            if last.ident == "Option" {
                if let syn::PathArguments::AngleBracketed(args) = &last.arguments {
                    if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                        return vec_inner_type(inner);
                    }
                }
            }
        }
    }
    None
}

// =============================================================
// Сбор полей + валидации
// =============================================================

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
        let field_attrs = parse_field_repo_attrs(&field.attrs)?;
        let domain_attrs = parse_domain_field(&field.attrs)?;

        // --- Валидация комбинаций флагов ---

        if field_attrs.returning && field_attrs.insert_skip {
            return Err(syn::Error::new_spanned(
                &rust_name,
                "`#[repo(returning)]` and `#[repo(insert_skip)]` cannot be combined: \
                 `returning` = БД генерирует и возвращает; \
                 `insert_skip` = БД генерирует без возврата",
            ));
        }

        if field_attrs.returning && field_attrs.update_skip {
            return Err(syn::Error::new_spanned(
                &rust_name,
                "`#[repo(returning)]` and `#[repo(update_skip)]` cannot be combined: \
                 `returning`-поля никогда не апдейтятся",
            ));
        }

        let (db_type, db_type_safe, db_type_uuid) = match parse_db_type(&field.attrs)? {
            Some(attr) => (Some(attr.path), attr.safe, attr.uuid),
            None => (None, false, false),
        };
        if db_type_uuid
            && (db_type_safe
                || !matches!(&field.ty, syn::Type::Array(a) if quote!(#a).to_string().replace(" ", "") == "[u8;16]"))
        {
            return Err(syn::Error::new_spanned(
                field,
                "db_type uuid requires [u8; 16] without safe",
            ));
        }
        let no_accessor = parse_no_accessor(&field.attrs);

        name_to_index.insert(column_name.clone(), i);

        fields.push(FieldInfo {
            rust_name,
            rust_type: field.ty.clone(),
            column_name,
            sqlx_type,
            index_kind,
            returning: field_attrs.returning,
            insert_skip: field_attrs.insert_skip,
            update_skip: field_attrs.update_skip,
            db_type,
            db_type_safe,
            db_type_uuid,
            no_accessor,
            domain: domain_attrs.present,
            domain_convert: domain_attrs.convert,
            domain_rename: domain_attrs.rename,
        });
    }

    // --- Проверки, связанные с partial ---

    if attrs.partial {
        for f in &fields {
            if f.returning {
                return Err(syn::Error::new_spanned(
                    &f.rust_name,
                    "`#[repo(returning)]` cannot be used on `#[repo(partial)]` struct \
                     (no insert)",
                ));
            }
            if f.insert_skip {
                return Err(syn::Error::new_spanned(
                    &f.rust_name,
                    "`#[repo(insert_skip)]` cannot be used on `#[repo(partial)]` struct \
                     (no insert)",
                ));
            }
            if f.update_skip {
                return Err(syn::Error::new_spanned(
                    &f.rust_name,
                    "`#[repo(update_skip)]` cannot be used on `#[repo(partial)]` struct \
                     (no insert, flags meaningless)",
                ));
            }
        }
    }

    // --- Проверки, связанные с domain ---

    let has_domain_fields = fields.iter().any(|f| f.domain);

    match (attrs.domain.is_some(), has_domain_fields) {
        (true, false) => {
            return Err(syn::Error::new_spanned(
                input,
                "`#[repo(domain(...))]` requires at least one field marked with `#[domain]`",
            ));
        }
        (false, true) => {
            // Найти первое поле с #[domain] для точного span.
            let field = fields.iter().find(|f| f.domain).unwrap();
            return Err(syn::Error::new_spanned(
                &field.rust_name,
                "`#[domain]` is only allowed on structs with `#[repo(domain(...))]`",
            ));
        }
        _ => {}
    }

    // --- Сбор pk_indices ---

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

    // --- insert_skip на PK запрещён ---

    for &i in &pk_indices {
        if fields[i].insert_skip {
            return Err(syn::Error::new_spanned(
                &fields[i].rust_name,
                "`#[repo(insert_skip)]` on PK is not allowed: \
                 PK is either explicit (no attr) or generated by DB (`returning`)",
            ));
        }
    }

    // --- Первая часть PK не может быть returning при композитном PK ---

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
