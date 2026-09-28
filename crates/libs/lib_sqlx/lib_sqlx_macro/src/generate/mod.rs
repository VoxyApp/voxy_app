//! Точка входа генерации: SQL-константы + методы + проекции + акцессоры + домен.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, Result};

use crate::attrs::{parse_repo_attrs, parse_table};
use crate::fields::collect;

mod accessors;
mod domain;
#[cfg(feature = "filter")]
mod find_filtered;
mod methods;
mod new_model;
mod sql;
mod update_model;

pub fn expand(input: DeriveInput) -> Result<TokenStream> {
    let struct_ident = input.ident.clone();
    let table = parse_table(&input)?;
    let attrs = parse_repo_attrs(&input)?;
    let collected = collect(&input, &attrs)?;

    let new_model = new_model::expand(&struct_ident, &attrs, &collected)?;
    let update_model = update_model::expand(&struct_ident, &attrs, &collected)?;
    let domain_impl = domain::expand(&struct_ident, &attrs, &collected)?;

    let sql_consts = sql::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
    )?;
    let methods = methods::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
    )?;
    let accessors = accessors::generate(&struct_ident, &collected.fields)?;

    #[cfg(feature = "filter")]
    let filtered = find_filtered::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
    )?;

    #[cfg(not(feature = "filter"))]
    let _ = &attrs;

    #[cfg(not(feature = "filter"))]
    let filtered = quote! {};

    Ok(quote! {
        #new_model
        #update_model
        #domain_impl
        #sql_consts
        #methods
        #accessors
        #filtered
    })
}
