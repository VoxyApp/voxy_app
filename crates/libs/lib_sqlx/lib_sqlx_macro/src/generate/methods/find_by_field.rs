//! Генерация `find_by_<field>` (`#[unique]`) и `find_all_by_<field>` (`#[index]`).
//!
//! При `#[repo(domain(User))]`:
//! - `find_by_<field>` / `find_all_by_<field>` возвращают `User`.
//! - `_raw`-версии возвращают `Self`.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::attrs::{IndexKind, RepoAttrs};
use crate::fields::FieldInfo;
use crate::generate::sql;

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    kind: IndexKind,
    field_idx: usize,
    scope_idx: Option<usize>,
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    match kind {
        IndexKind::Unique => {
            generate_unique(struct_ident, table, fields, field_idx, scope_idx, attrs)
        }
        IndexKind::Index => {
            generate_index(struct_ident, table, fields, field_idx, scope_idx, attrs)
        }
    }
}

fn generate_unique(
    _struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    field_idx: usize,
    scope_idx: Option<usize>,
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let db = attrs.backend.database();
    let field = &fields[field_idx];
    let method_name = Ident::new(&format!("find_by_{}", field.column_name), Span::call_site());
    let raw_method_name = Ident::new(
        &format!("find_by_{}_raw", field.column_name),
        Span::call_site(),
    );
    let param_name = &field.rust_name;
    let param_ty = field.public_param_type();
    let field_bind = field.db_bind_expr_param();

    let l_sql = LitStr::new(
        &sql::select_by_field(attrs.backend, table, fields, field_idx, scope_idx),
        Span::call_site(),
    );

    let (scope_param, scope_bind) = match scope_idx {
        Some(idx) => {
            let scope_field = &fields[idx];
            let scope_name = &scope_field.rust_name;
            let scope_ty = scope_field.public_param_type();
            let scope_bind = scope_field.db_bind_expr_param();
            (quote! { #scope_name: #scope_ty, }, quote! { #scope_bind, })
        }
        None => (quote! {}, quote! {}),
    };

    let (return_ty, convert_opt) = if let Some(domain) = &attrs.domain {
        (
            quote! { #domain },
            quote! { .map(::core::convert::Into::into) },
        )
    } else {
        (quote! { Self }, quote! {})
    };

    let main_method = quote! {
        pub async fn #method_name<'e>(
            pool: impl sqlx::Executor<'e, Database = #db>,
            #scope_param
            #param_name: #param_ty,
        ) -> sqlx::Result<Option<#return_ty>> {
            let db = sqlx::query_as!(Self, #l_sql, #scope_bind #field_bind)
                .fetch_optional(pool)
                .await?;
            Ok(db #convert_opt)
        }
    };

    let raw_method = if attrs.domain.is_some() {
        quote! {
            pub async fn #raw_method_name<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #scope_param
                #param_name: #param_ty,
            ) -> sqlx::Result<Option<Self>> {
                sqlx::query_as!(Self, #l_sql, #scope_bind #field_bind)
                    .fetch_optional(pool)
                    .await
            }
        }
    } else {
        quote! {}
    };

    Ok(quote! {
        #main_method
        #raw_method
    })
}

fn generate_index(
    _struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    field_idx: usize,
    scope_idx: Option<usize>,
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let db = attrs.backend.database();
    let field = &fields[field_idx];
    let method_name = Ident::new(
        &format!("find_all_by_{}", field.column_name),
        Span::call_site(),
    );
    let raw_method_name = Ident::new(
        &format!("find_all_by_{}_raw", field.column_name),
        Span::call_site(),
    );
    let param_name = &field.rust_name;
    let param_ty = field.public_param_type();
    let field_bind = field.db_bind_expr_param();

    let l_sql = LitStr::new(
        &sql::select_by_field(attrs.backend, table, fields, field_idx, scope_idx),
        Span::call_site(),
    );

    let (scope_param, scope_bind) = match scope_idx {
        Some(idx) => {
            let scope_field = &fields[idx];
            let scope_name = &scope_field.rust_name;
            let scope_ty = scope_field.public_param_type();
            let scope_bind = scope_field.db_bind_expr_param();
            (quote! { #scope_name: #scope_ty, }, quote! { #scope_bind, })
        }
        None => (quote! {}, quote! {}),
    };

    let (return_ty, convert_vec) = if let Some(domain) = &attrs.domain {
        (
            quote! { #domain },
            quote! { .into_iter().map(::core::convert::Into::into).collect() },
        )
    } else {
        (quote! { Self }, quote! {})
    };

    let main_method = quote! {
        pub async fn #method_name<'e>(
            pool: impl sqlx::Executor<'e, Database = #db>,
            #scope_param
            #param_name: #param_ty,
        ) -> sqlx::Result<Vec<#return_ty>> {
            let rows = sqlx::query_as!(Self, #l_sql, #scope_bind #field_bind)
                .fetch_all(pool)
                .await?;
            Ok(rows #convert_vec)
        }
    };

    let raw_method = if attrs.domain.is_some() {
        quote! {
            pub async fn #raw_method_name<'e>(
                pool: impl sqlx::Executor<'e, Database = #db>,
                #scope_param
                #param_name: #param_ty,
            ) -> sqlx::Result<Vec<Self>> {
                sqlx::query_as!(Self, #l_sql, #scope_bind #field_bind)
                    .fetch_all(pool)
                    .await
            }
        }
    } else {
        quote! {}
    };

    Ok(quote! {
        #main_method
        #raw_method
    })
}
