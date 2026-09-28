//! Генерация `NewXxx` — проекции для `INSERT`.
//!
//! `NewXxx` содержит только те поля, которые реально биндятся в
//! `INSERT ... (cols) VALUES ($N)`:
//!
//! - Исключаются `#[repo(returning)]`-поля: их генерирует БД,
//!   они возвращаются через `RETURNING`.
//! - Исключаются `#[repo(insert_skip)]` и `#[repo(audit)]`-поля:
//!   их заполняет `DEFAULT` в миграции.
//!
//! **Строки и векторы заимствуются**:
//!
//! - `String` → `&'a str`
//! - `Option<String>` → `Option<&'a str>`
//! - `Vec<T>` → `&'a [T]`
//!
//! `'a` добавляется только если есть хоть одно заимствующее поле.
//!
//! `#[db_type]`-поля остаются по значению — это доменные типы
//! (`TenantId`, `Region`, `PermMask`, ...), они `Copy`.
//!
//! `From<NewXxx> for DbXxx` **не генерируется**.
//!
//! Для `#[repo(partial)]`-структур `NewXxx` не генерируется.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Ident, Result};

use crate::attrs::RepoAttrs;
use crate::fields::{insertable_fields, needs_lifetime_for_insert, CollectedFields};

pub fn expand(
    struct_ident: &Ident,
    attrs: &RepoAttrs,
    collected: &CollectedFields,
) -> Result<TokenStream> {
    if attrs.partial {
        return Ok(quote! {});
    }

    let insertable = insertable_fields(&collected.fields);

    if insertable.is_empty() {
        return Err(syn::Error::new_spanned(
            struct_ident,
            "#[derive(Repo)]: no insertable fields \
             (all are `returning`, `insert_skip`, or `audit`)",
        ));
    }

    let new_ident = Ident::new(&format!("New{}", struct_ident), struct_ident.span());

    let needs_lifetime = needs_lifetime_for_insert(&collected.fields);

    let fields = insertable.iter().map(|f| {
        let name = &f.rust_name;
        let ty = f.model_field_type();
        quote! { pub #name: #ty }
    });

    let generics = if needs_lifetime {
        quote! { <'a> }
    } else {
        quote! {}
    };

    Ok(quote! {
        /// Проекция для `INSERT`.
        ///
        /// Содержит только те поля, которые реально биндятся в
        /// `INSERT ... VALUES ($N)`:
        ///
        /// - без `#[repo(returning)]` — БД возвращает их через `RETURNING`;
        /// - без `#[repo(insert_skip)]` / `#[repo(audit)]` — БД заполняет через `DEFAULT`.
        ///
        /// `String`-поля заимствуются как `&'a str`, `Vec<T>` — как `&'a [T]`,
        /// чтобы не аллоцировать на каждый `insert`.
        #[derive(Debug, Clone)]
        pub struct #new_ident #generics {
            #(#fields),*
        }
    })
}
