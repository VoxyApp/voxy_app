//! Генерация SQL-строк.
//!
//! Все SQL-запросы строятся как строки и передаются в `query_as!`/`query!`
//! через `LitStr`, поэтому SQL проверяется на этапе компиляции.
//!
//! - `INSERT` использует `is_insertable()` — те же поля, что в `NewXxx`.
//! - `UPDATE` использует `is_set_clause()` для `SET` и `pk_indices` для `WHERE`.
//! - `has_set_fields()` — общий предикат «есть ли хоть одно SET-поле».

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Ident, LitStr, Result};

use crate::attrs::RepoAttrs;
use crate::fields::FieldInfo;

// =============================================================
// Предикаты
// =============================================================

/// Есть ли в структуре хоть одно поле, попадающее в `SET`?
///
/// Если нет — `UpdateXxx`/`update` не генерируются. Пример: `DbUserRole`
/// (M:N-связь, все не-PK поля — `audit`/`update_skip`).
pub fn has_set_fields(fields: &[FieldInfo], pk_indices: &[usize]) -> bool {
    fields
        .iter()
        .enumerate()
        .any(|(i, f)| f.is_set_clause(pk_indices.contains(&i)))
}

// =============================================================
// SELECT
// =============================================================

pub fn select(table: &str, fields: &[FieldInfo]) -> String {
    let cols = fields
        .iter()
        .map(column_expr)
        .collect::<Vec<_>>()
        .join(", ");
    format!("SELECT {} FROM {}", cols, table)
}

/// `SELECT col1, col2, ... FROM tbl` — без `AS "..."`, для runtime-запросов.
pub fn select_plain(table: &str, fields: &[FieldInfo]) -> String {
    let cols = fields
        .iter()
        .map(|f| f.column_name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    format!("SELECT {} FROM {}", cols, table)
}

pub fn select_by_pk(table: &str, fields: &[FieldInfo], pk_indices: &[usize]) -> String {
    let cols = fields
        .iter()
        .map(column_expr)
        .collect::<Vec<_>>()
        .join(", ");
    let where_clause = pk_indices
        .iter()
        .enumerate()
        .map(|(i, &idx)| format!("{} = ${}", fields[idx].column_name, i + 1))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!("SELECT {} FROM {} WHERE {}", cols, table, where_clause)
}

pub fn select_in_scope(table: &str, fields: &[FieldInfo], scope_idx: usize) -> String {
    let cols = fields
        .iter()
        .map(column_expr)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "SELECT {} FROM {} WHERE {} = $1",
        cols, table, fields[scope_idx].column_name
    )
}

pub fn select_by_field(
    table: &str,
    fields: &[FieldInfo],
    field_idx: usize,
    scope_idx: Option<usize>,
) -> String {
    let cols = fields
        .iter()
        .map(column_expr)
        .collect::<Vec<_>>()
        .join(", ");

    match scope_idx {
        Some(si) => format!(
            "SELECT {} FROM {} WHERE {} = $1 AND {} = $2",
            cols, table, fields[si].column_name, fields[field_idx].column_name
        ),
        None => format!(
            "SELECT {} FROM {} WHERE {} = $1",
            cols, table, fields[field_idx].column_name
        ),
    }
}

// =============================================================
// INSERT
// =============================================================

/// `INSERT INTO t (cols...) VALUES ($1...) [RETURNING ...]`.
///
/// Колонки: `is_insertable()` — те же поля, что в `NewXxx`.
/// Placeholders нумеруются с $1 в порядке появления `insertable`-полей.
pub fn insert(table: &str, fields: &[FieldInfo]) -> String {
    let insert_fields: Vec<&FieldInfo> = fields.iter().filter(|f| f.is_insertable()).collect();

    let cols = insert_fields
        .iter()
        .map(|f| f.column_name.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    let placeholders = (1..=insert_fields.len())
        .map(|i| format!("${}", i))
        .collect::<Vec<_>>()
        .join(", ");

    let returning_fields: Vec<&FieldInfo> = fields.iter().filter(|f| f.returning).collect();

    let returning = if returning_fields.is_empty() {
        String::new()
    } else {
        let cols = returning_fields
            .iter()
            .map(|f| column_expr(f))
            .collect::<Vec<_>>()
            .join(", ");
        format!(" RETURNING {}", cols)
    };

    format!(
        "INSERT INTO {} ({}) VALUES ({}){}",
        table, cols, placeholders, returning
    )
}

// =============================================================
// UPDATE
// =============================================================

/// `UPDATE t SET cols... WHERE pk...`.
///
/// `SET`: `is_set_clause()` — не PK, не `returning`, не `update_skip`.
/// `WHERE`: PK-компоненты в порядке `#[pk(...)]`.
pub fn update(table: &str, fields: &[FieldInfo], pk_indices: &[usize]) -> String {
    let mut set_clauses = Vec::new();
    let mut param_idx = 1usize;

    for (i, f) in fields.iter().enumerate() {
        if !f.is_set_clause(pk_indices.contains(&i)) {
            continue;
        }
        set_clauses.push(format!("{} = ${}", f.column_name, param_idx));
        param_idx += 1;
    }

    let where_clause = pk_indices
        .iter()
        .map(|&idx| {
            let s = format!("{} = ${}", fields[idx].column_name, param_idx);
            param_idx += 1;
            s
        })
        .collect::<Vec<_>>()
        .join(" AND ");

    format!(
        "UPDATE {} SET {} WHERE {}",
        table,
        set_clauses.join(", "),
        where_clause
    )
}

// =============================================================
// DELETE / EXISTS / COUNT
// =============================================================

pub fn delete_by_pk(table: &str, fields: &[FieldInfo], pk_indices: &[usize]) -> String {
    let where_clause = pk_indices
        .iter()
        .enumerate()
        .map(|(i, &idx)| format!("{} = ${}", fields[idx].column_name, i + 1))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!("DELETE FROM {} WHERE {}", table, where_clause)
}

pub fn exists_by_pk(table: &str, fields: &[FieldInfo], pk_indices: &[usize]) -> String {
    let where_clause = pk_indices
        .iter()
        .enumerate()
        .map(|(i, &idx)| format!("{} = ${}", fields[idx].column_name, i + 1))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!(
        r#"SELECT EXISTS(SELECT 1 FROM {} WHERE {}) AS "exists!""#,
        table, where_clause
    )
}

pub fn count_in_scope(table: &str, fields: &[FieldInfo], scope_idx: usize) -> String {
    format!(
        r#"SELECT COUNT(*) AS "count!" FROM {} WHERE {} = $1"#,
        table, fields[scope_idx].column_name
    )
}

fn column_expr(f: &FieldInfo) -> String {
    match &f.sqlx_type {
        Some(ty) => format!(r#"{} AS "{}!: {}""#, f.column_name, f.column_name, ty),
        None => f.column_name.clone(),
    }
}

// =============================================================
// SQL-константы
// =============================================================

pub fn generate(
    struct_ident: &Ident,
    table: &str,
    fields: &[FieldInfo],
    pk_indices: &[usize],
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    let l_select = LitStr::new(&select(table, fields), Span::call_site());
    let l_select_by_pk = LitStr::new(&select_by_pk(table, fields, pk_indices), Span::call_site());
    let l_exists = LitStr::new(&exists_by_pk(table, fields, pk_indices), Span::call_site());
    let l_delete = LitStr::new(&delete_by_pk(table, fields, pk_indices), Span::call_site());

    let has_set = has_set_fields(fields, pk_indices);

    let update_const = if has_set {
        let l_update = LitStr::new(&update(table, fields, pk_indices), Span::call_site());
        quote! { pub const SQL_UPDATE: &'static str = #l_update; }
    } else {
        quote! {}
    };

    let insert_const = if attrs.partial {
        quote! {}
    } else {
        let l_insert = LitStr::new(&insert(table, fields), Span::call_site());
        quote! { pub const SQL_INSERT: &'static str = #l_insert; }
    };

    let scope_consts = if pk_indices.len() > 1 {
        let scope_idx = pk_indices[0];
        let l_select_in_scope = LitStr::new(
            &select_in_scope(table, fields, scope_idx),
            Span::call_site(),
        );
        let l_count = LitStr::new(&count_in_scope(table, fields, scope_idx), Span::call_site());
        quote! {
            pub const SQL_SELECT_IN_SCOPE: &'static str = #l_select_in_scope;
            pub const SQL_COUNT_IN_SCOPE: &'static str = #l_count;
        }
    } else {
        quote! {}
    };

    Ok(quote! {
        impl #struct_ident {
            pub const SQL_SELECT: &'static str = #l_select;
            pub const SQL_SELECT_BY_PK: &'static str = #l_select_by_pk;
            #scope_consts
            #update_const
            #insert_const
            pub const SQL_DELETE_BY_PK: &'static str = #l_delete;
            pub const SQL_EXISTS_BY_PK: &'static str = #l_exists;
        }
    })
}
