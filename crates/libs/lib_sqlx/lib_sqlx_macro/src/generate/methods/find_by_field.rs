use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::attrs::IndexKind;
use crate::fields::FieldInfo;
use crate::generate::sql;

pub fn generate_unique(
    _struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    field_idx: usize,
    scope_idx: Option<usize>,
) -> Result<TokenStream> {
    let field = &fields[field_idx];
    let method_name = Ident::new(&format!("find_by_{}", field.column_name), Span::call_site());
    let param_name = &field.rust_name;
    let param_ty = field.public_param_type();
    let field_bind = field.db_bind_expr_param();

    let l_sql = LitStr::new(
        &sql::select_by_field(table, fields, field_idx, scope_idx),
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

    Ok(quote! {
        pub async fn #method_name(
            pool: &sqlx::PgPool,
            #scope_param
            #param_name: #param_ty,
        ) -> sqlx::Result<Option<Self>> {
            sqlx::query_as!(Self, #l_sql, #scope_bind #field_bind)
                .fetch_optional(pool)
                .await
        }
    })
}

pub fn generate_index(
    _struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    field_idx: usize,
    scope_idx: Option<usize>,
) -> Result<TokenStream> {
    let field = &fields[field_idx];
    let method_name = Ident::new(
        &format!("find_all_by_{}", field.column_name),
        Span::call_site(),
    );
    let param_name = &field.rust_name;
    let param_ty = field.public_param_type();
    let field_bind = field.db_bind_expr_param();

    let l_sql = LitStr::new(
        &sql::select_by_field(table, fields, field_idx, scope_idx),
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

    Ok(quote! {
        pub async fn #method_name(
            pool: &sqlx::PgPool,
            #scope_param
            #param_name: #param_ty,
        ) -> sqlx::Result<Vec<Self>> {
            sqlx::query_as!(Self, #l_sql, #scope_bind #field_bind)
                .fetch_all(pool)
                .await
        }
    })
}

/// Диспатч по `IndexKind`.
pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    kind: IndexKind,
    field_idx: usize,
    scope_idx: Option<usize>,
) -> Result<TokenStream> {
    match kind {
        IndexKind::Unique => generate_unique(struct_ident, table, fields, field_idx, scope_idx),
        IndexKind::Index => generate_index(struct_ident, table, fields, field_idx, scope_idx),
    }
}
