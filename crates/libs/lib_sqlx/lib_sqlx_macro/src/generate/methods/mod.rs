//! Генерация CRUD-методов.
//!
//! - `find_*` — принимают доменные типы; возвращают `User` или `DbUser`.
//! - `insert` — принимает `NewXxx`.
//! - `update` — принимает `UpdateXxx`.
//! - `delete_by_pk`, `exists_by_pk` — без изменений.
//! - `find_by_<field>`/`find_all_by_<field>` — то же правило domain/raw.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Ident, Result};

use crate::attrs::RepoAttrs;
use crate::fields::FieldInfo;
use crate::generate::sql;

mod delete;
mod find;
mod find_by_field;
mod insert;
mod update;

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    pk_indices: &[usize],
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let find = find::generate(struct_ident, table, fields, pk_indices, attrs)?;
    let delete = delete::generate(struct_ident, table, fields, pk_indices, attrs)?;

    let update = if sql::has_set_fields(fields, pk_indices) {
        update::generate(struct_ident, table, fields, pk_indices, attrs)?
    } else {
        quote! {}
    };

    let insert = if attrs.partial {
        quote! {}
    } else {
        insert::generate(struct_ident, table, fields, attrs)?
    };

    // scope = pk_indices[0], если PK композитный
    let scope_idx = if pk_indices.len() > 1 {
        Some(pk_indices[0])
    } else {
        None
    };

    // #[unique] / #[index] методы
    let mut indexed_methods = Vec::new();
    for (i, f) in fields.iter().enumerate() {
        if let Some(kind) = f.index_kind {
            indexed_methods.push(find_by_field::generate(
                struct_ident,
                table,
                fields,
                kind,
                i,
                scope_idx,
                attrs,
            )?);
        }
    }

    let indexed_impl = if indexed_methods.is_empty() {
        quote! {}
    } else {
        quote! {
            impl #struct_ident {
                #(#indexed_methods)*
            }
        }
    };

    Ok(quote! {
        #find
        #update
        #insert
        #delete
        #indexed_impl
    })
}
