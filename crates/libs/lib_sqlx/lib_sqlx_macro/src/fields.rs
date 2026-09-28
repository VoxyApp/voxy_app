//! Разбор полей структуры в `FieldInfo` и методы классификации типов.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Ident, Result};

use crate::attrs::{
    parse_db_type, parse_field_repo_attrs, parse_index_kind, parse_no_accessor, parse_sqlx_type,
    IndexKind, RepoAttrs,
};

pub struct FieldInfo {
    pub rust_name: Ident,
    pub rust_type: syn::Type,
    pub column_name: String,
    pub sqlx_type: Option<String>,
    pub index_kind: Option<IndexKind>,

    // --- insert/update проекции ---
    /// `#[repo(returning)]` — БД генерирует значение, возвращает через RETURNING.
    pub returning: bool,
    /// `#[repo(insert_skip)]` — БД заполняет через DEFAULT, поле не биндится при INSERT.
    pub insert_skip: bool,
    /// `#[repo(update_skip)]` — поле не меняется через UPDATE.
    pub update_skip: bool,

    // --- доменный тип ---
    pub db_type: Option<syn::Path>,
    pub db_type_safe: bool,
    pub no_accessor: bool,
}

impl FieldInfo {
    // =============================================================
    // Методы, управляющие составом проекций
    // =============================================================

    /// Поле попадает в `NewXxx`?
    ///
    /// Нет, если: `returning` (БД генерирует) или `insert_skip` (DEFAULT).
    #[inline]
    pub fn is_insertable(&self) -> bool {
        !self.returning && !self.insert_skip
    }

    /// Поле попадает в `UpdateXxx`?
    ///
    /// PK-поля **всегда** попадают — нужны для `WHERE`.
    /// Остальные — если `!returning && !update_skip`.
    #[inline]
    pub fn is_in_update_model(&self, is_pk: bool) -> bool {
        if is_pk {
            return true;
        }
        !self.returning && !self.update_skip
    }

    /// Поле идёт в `SET` при `UPDATE`?
    ///
    /// PK никогда (это `WHERE`). `returning` никогда. `update_skip` никогда.
    /// `insert_skip` — **да** (можно менять при update).
    #[inline]
    pub fn is_set_clause(&self, is_pk: bool) -> bool {
        !is_pk && !self.returning && !self.update_skip
    }

    // =============================================================
    // Биндинги
    // =============================================================

    /// Биндинг поля `item.field` для `NewXxx` / `UpdateXxx`.
    ///
    /// Поля `NewX`/`UpdateX` **уже заимствуют** строки и векторы
    /// (`&'a str`, `Option<&'a str>`, `&'a [T]`), поэтому для них
    /// bind — просто `item.field`.
    ///
    /// | `#[db_type]`? | `TypeKind`    | Bind                                        |
    /// |---------------|---------------|---------------------------------------------|
    /// | да            | `Array`       | `&AsDb::as_db(item.field)`                  |
    /// | да            | прочее        | `AsDb::as_db(item.field)`                   |
    /// | нет           | `String`      | `item.field` (уже `&str`)                   |
    /// | нет           | `OptString`   | `item.field` (уже `Option<&str>`)           |
    /// | нет           | `Vec`         | `item.field` (уже `&[T]`)                   |
    /// | нет           | `Option<T>`   | `item.field` (по значению)                  |
    /// | нет           | `Array`       | `&item.field`                               |
    /// | нет           | `Copy`        | `item.field`                                |
    /// | нет           | `Ref`         | `&item.field`                               |
    pub fn db_bind_expr_new(&self) -> TokenStream {
        let name = &self.rust_name;
        let kind = classify_type(&self.rust_type);

        if self.db_type.is_some() {
            return match kind {
                TypeKind::Array => quote! { &::lib_sqlx::AsDb::as_db(item.#name) },
                _ => quote! { ::lib_sqlx::AsDb::as_db(item.#name) },
            };
        }

        match kind {
            TypeKind::String => quote! { item.#name },
            TypeKind::OptString => quote! { item.#name },
            TypeKind::Vec => quote! { item.#name },
            TypeKind::Option => quote! { item.#name },
            TypeKind::Array => quote! { &item.#name },
            TypeKind::Copy => quote! { item.#name },
            TypeKind::Ref => quote! { &item.#name },
        }
    }

    /// Биндинг поля `item.field` для `UpdateXxx` (SET + WHERE).
    ///
    /// Семантика та же, что у `db_bind_expr_new`.
    pub fn db_bind_expr_update(&self) -> TokenStream {
        self.db_bind_expr_new()
    }

    /// Биндинг параметра функции для `find_*`-методов: `name` — идентификатор
    /// параметра, а не поле.
    ///
    /// Для `#[db_type]`-полей вызывает `AsDb::as_db`, кроме
    /// `String`/`Option<String>`/`Vec<_>` — там уже `&str`/`Option<&str>`/`&[T]`.
    pub fn db_bind_expr_param(&self) -> TokenStream {
        if self.db_type.is_none() {
            return self.bind_expr_param();
        }
        let name = &self.rust_name;
        let kind = classify_type(&self.rust_type);
        match kind {
            TypeKind::String | TypeKind::OptString | TypeKind::Vec => self.bind_expr_param(),
            TypeKind::Array => quote! { &::lib_sqlx::AsDb::as_db(#name) },
            _ => quote! { ::lib_sqlx::AsDb::as_db(#name) },
        }
    }

    /// Биндинг параметра функции без `AsDb::as_db`.
    pub fn bind_expr_param(&self) -> TokenStream {
        let name = &self.rust_name;
        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &#name },
            TypeKind::OptString => quote! { #name.as_deref() },
            TypeKind::Vec => quote! { &#name },
            TypeKind::Option => quote! { #name },
            TypeKind::Array => quote! { &#name },
            TypeKind::Copy => quote! { #name },
            TypeKind::Ref => quote! { &#name },
        }
    }

    /// Биндинг поля `item.field` из `item: &Self` — legacy full-row update.
    pub fn bind_expr(&self) -> TokenStream {
        let name = &self.rust_name;
        match classify_type(&self.rust_type) {
            TypeKind::String => quote! { &item.#name },
            TypeKind::OptString => quote! { item.#name.as_deref() },
            TypeKind::Vec => quote! { &item.#name },
            TypeKind::Option => quote! { item.#name.clone() },
            TypeKind::Array => quote! { &item.#name },
            TypeKind::Copy => quote! { item.#name },
            TypeKind::Ref => quote! { &item.#name },
        }
    }

    // =============================================================
    // Типы для сигнатур
    // =============================================================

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

    /// Тип параметра для `find_*` (String → &str, Vec<T> → &[T]).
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

    // =============================================================
    // Типы для `NewX` / `UpdateX`
    // =============================================================

    /// Тип поля в `NewX`/`UpdateX`.
    ///
    /// - `String`         → `&'a str`
    /// - `Option<String>` → `Option<&'a str>`
    /// - `Vec<T>`         → `&'a [T]`
    /// - `Option<Vec<T>>` → `Option<&'a [T]>`
    /// - `#[db_type]`     → доменный тип (без lifetime)
    /// - всё остальное    → как в исходной структуре
    pub fn model_field_type(&self) -> TokenStream {
        // `#[db_type]` — доменный тип по значению, без заимствования.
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

    /// Нужен ли `'a` для этого поля (заимствует ли оно строку/вектор).
    pub fn model_field_borrows(&self) -> bool {
        if self.db_type.is_some() {
            return false;
        }
        matches!(
            classify_type(&self.rust_type),
            TypeKind::String | TypeKind::OptString | TypeKind::Vec
        ) || option_vec_inner_type(&self.rust_type).is_some()
    }

    /// `Option<T>` ли тип.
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
// Хелперы для генераторов (new_model, update_model, insert, update)
// =============================================================

/// Поля, попадающие в `NewXxx`, в порядке исходной структуры.
pub fn insertable_fields(fields: &[FieldInfo]) -> Vec<&FieldInfo> {
    fields.iter().filter(|f| f.is_insertable()).collect()
}

/// Поля, попадающие в `UpdateXxx`, в порядке исходной структуры.
///
/// Включает PK-поля (они нужны для `WHERE`) и SET-поля.
pub fn updateable_fields<'a>(fields: &'a [FieldInfo], pk_indices: &[usize]) -> Vec<&'a FieldInfo> {
    let pk_set: std::collections::HashSet<usize> = pk_indices.iter().copied().collect();
    fields
        .iter()
        .enumerate()
        .filter(|(i, f)| f.is_in_update_model(pk_set.contains(i)))
        .map(|(_, f)| f)
        .collect()
}

/// Есть ли среди полей `NewXxx` хотя бы одно заимствующее?
///
/// От этого зависит, генерировать ли `struct NewX<'a>` и
/// принимать ли `insert(pool, item: NewX<'_>)`.
///
/// Идемпотентно с `insertable_fields` — обе функции используют
/// `is_insertable`, поэтому "заимствует ли хоть одно" совпадает
/// в `new_model.rs` и `insert.rs`.
pub fn needs_lifetime_for_insert(fields: &[FieldInfo]) -> bool {
    fields
        .iter()
        .filter(|f| f.is_insertable())
        .any(|f| f.model_field_borrows())
}

/// Есть ли среди полей `UpdateXxx` хотя бы одно заимствующее?
///
/// От этого зависит, генерировать ли `struct UpdateX<'a>` и
/// принимать ли `update(pool, item: UpdateX<'_>)`.
pub fn needs_lifetime_for_update(fields: &[FieldInfo], pk_indices: &[usize]) -> bool {
    let pk_set: std::collections::HashSet<usize> = pk_indices.iter().copied().collect();
    fields
        .iter()
        .enumerate()
        .filter(|(i, f)| f.is_in_update_model(pk_set.contains(i)))
        .any(|(_, f)| f.model_field_borrows())
}

// =============================================================
// Классификация типов
// =============================================================

/// Категории типов, определяющие вид bind-выражения.
pub enum TypeKind {
    /// `String` → в `NewX`: `&'a str`.
    String,

    /// `Option<String>` → в `NewX`: `Option<&'a str>`.
    OptString,

    /// `Option<T>` (T ≠ String, T ≠ Vec) → `Option<T>`.
    Option,

    /// `Vec<T>` → в `NewX`: `&'a [T]`.
    Vec,

    /// `[u8; N]` → `&item.field` (для BYTEA).
    Array,

    /// `i8`/`i16`/`i32`/`i64`/`u8`/`u16`/`u32`/`u64`/`bool`/`Uuid`/`DateTime`.
    Copy,

    /// Всё остальное → `&item.field`.
    Ref,
}

pub fn classify_type(ty: &syn::Type) -> TypeKind {
    match ty {
        // Все массивы ([u8; N], [i32; K], ...).
        syn::Type::Array(_) => TypeKind::Array,

        // Ссылка → рекурсивно разворачиваем.
        syn::Type::Reference(r) => classify_type(&r.elem),

        syn::Type::Path(p) => {
            let last = match p.path.segments.last() {
                Some(s) => s,
                None => return TypeKind::Ref,
            };
            let name = last.ident.to_string();

            match name.as_str() {
                "String" => TypeKind::String,

                "Option" => {
                    // Option<String> → OptString; Option<T> (T≠String) → Option.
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

/// Внутренний тип `Vec<T>` → `Some(T)`.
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

/// `Option<Vec<T>>` → `Some(T)`.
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
            returning: field_attrs.returning,
            insert_skip: field_attrs.insert_skip,
            update_skip: field_attrs.update_skip,
            db_type,
            db_type_safe,
            no_accessor,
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
