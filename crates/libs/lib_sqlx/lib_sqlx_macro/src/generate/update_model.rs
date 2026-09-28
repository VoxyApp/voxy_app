//! Генерация `UpdateXxx` — проекции для `UPDATE`.
//!
//! `UpdateXxx` содержит:
//!
//! - **Все PK-поля** — нужны для `WHERE` (даже `returning`-PK: значение
//!   уже есть, апдейтить нельзя, но надо найти строку).
//! - **SET-поля**: не PK, не `returning`, не `update_skip`.
//!   `insert_skip`-поля **попадают** — их можно менять при update.
//!
//! **Строки и векторы заимствуются** так же, как в `NewXxx`.
//!
//! `UpdateXxx` **не генерируется** если нет SET-полей.
//!
//! `From<UpdateXxx> for DbXxx` **не генерируется**.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Ident, Result};

use crate::attrs::RepoAttrs;
use crate::fields::{needs_lifetime_for_update, updateable_fields, CollectedFields};
use crate::generate::sql::has_set_fields;

pub fn expand(
    struct_ident: &Ident,
    _attrs: &RepoAttrs,
    collected: &CollectedFields,
) -> Result<TokenStream> {
    // Нет SET-полей → UpdateXxx не нужен.
    if !has_set_fields(&collected.fields, &collected.pk_indices) {
        return Ok(quote! {});
    }

    let update_ident = Ident::new(&format!("Update{}", struct_ident), struct_ident.span());

    let update_fields = updateable_fields(&collected.fields, &collected.pk_indices);

    let needs_lifetime = needs_lifetime_for_update(&collected.fields, &collected.pk_indices);

    let fields = update_fields.iter().map(|f| {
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
        /// Проекция для `UPDATE`.
        ///
        /// Содержит PK-поля (для `WHERE`) и поля, участвующие в `SET`:
        ///
        /// - PK-поля — для `WHERE`. Никогда не попадают в `SET`.
        /// - `#[repo(insert_skip)]`-поля — включены, их можно менять при update.
        /// - `#[repo(returning)]` — исключены (БД-генерируемые, менять нельзя).
        /// - `#[repo(update_skip)]` и `#[repo(audit)]` — исключены.
        ///
        /// `String`-поля заимствуются как `&'a str`, `Vec<T>` — как `&'a [T]`.
        #[derive(Debug, Clone)]
        pub struct #update_ident #generics {
            #(#fields),*
        }
    })
}
