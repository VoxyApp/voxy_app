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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attrs::{parse_repo_attrs, Backend};

    #[test]
    fn backend_parsing() -> Result<()> {
        let input = syn::parse_quote! { #[pk(id)] struct Row { id: i64 } };
        assert_eq!(parse_repo_attrs(&input)?.backend, Backend::Postgres);
        let input = syn::parse_quote! {
            #[pk(id)] #[repo(backend = "sqlite")] struct Row { id: i64 }
        };
        assert_eq!(parse_repo_attrs(&input)?.backend, Backend::Sqlite);
        for attr in [
            quote! { backend = "mysql" },
            quote! { backend = 1 },
            quote! { backend = "sqlite", backend = "postgres" },
        ] {
            let input = syn::parse2(quote! { #[pk(id)] #[repo(#attr)] struct Row { id: i64 } })?;
            assert!(parse_repo_attrs(&input).is_err());
        }
        Ok(())
    }

    #[test]
    fn expansions_have_valid_syntax_and_executor_signatures() -> Result<()> {
        for backend in ["postgres", "sqlite"] {
            for extra in [
                quote! {},
                quote! { #[repo(partial)] },
                quote! { #[repo(domain(Domain))] },
            ] {
                let domain = if extra.to_string().contains("domain") {
                    quote! { #[domain] }
                } else {
                    quote! {}
                };
                let input = syn::parse2(quote! {
                    #[table("items")] #[pk(tenant_id, id)] #[repo(backend = #backend)] #extra
                    struct Row {
                        #domain #[db_type(Tenant)] tenant_id: i64,
                        id: i64,
                        #[unique] name: String,
                        #[index] value: i64,
                    }
                })?;
                let expanded = expand(input)?;
                let file: syn::File = syn::parse2(expanded.clone())?;
                let mut count = 0;
                for item in file.items {
                    if let syn::Item::Impl(item) = item {
                        for member in item.items {
                            if let syn::ImplItem::Fn(method) = member {
                                if method.sig.asyncness.is_some() {
                                    count += 1;
                                    let signature = quote! { #method }.to_string();
                                    assert!(signature.contains(
                                        "impl sqlx :: Executor < 'e , Database = sqlx ::"
                                    ));
                                }
                            }
                        }
                    }
                }
                assert!(count >= 8);
                let text = expanded.to_string();
                assert!(!text.contains("PgPool"));
                assert!(text.contains(if backend == "sqlite" {
                    "sqlx :: Sqlite"
                } else {
                    "sqlx :: Postgres"
                }));
                assert!(text.contains("sqlx :: query_as !"));
            }
        }
        Ok(())
    }

    #[test]
    fn dialect_sql_is_structural() -> Result<()> {
        let input = syn::parse_quote! {
            #[table("items")] #[pk(tenant_id, id)]
            struct Row { tenant_id: i64, id: i64, name: String }
        };
        let attrs = parse_repo_attrs(&input)?;
        let c = collect(&input, &attrs)?;
        let f = &c.fields;
        let pk = &c.pk_indices;
        use Backend::{Postgres as Pg, Sqlite as Sq};
        assert_eq!(
            sql::select_by_pk(Pg, "items", f, pk),
            "SELECT tenant_id, id, name FROM items WHERE tenant_id = $1 AND id = $2"
        );
        assert_eq!(
            sql::select_by_pk(Sq, "items", f, pk),
            r#"SELECT "tenant_id", "id", "name" FROM "items" WHERE "tenant_id" = ?1 AND "id" = ?2"#
        );
        assert_eq!(
            sql::insert(Sq, "items", f),
            r#"INSERT INTO "items" ("tenant_id", "id", "name") VALUES (?1, ?2, ?3)"#
        );
        assert_eq!(
            sql::update(Sq, "items", f, pk),
            r#"UPDATE "items" SET "name" = ?1 WHERE "tenant_id" = ?2 AND "id" = ?3"#
        );
        assert_eq!(
            sql::delete_by_pk(Sq, "items", f, pk),
            r#"DELETE FROM "items" WHERE "tenant_id" = ?1 AND "id" = ?2"#
        );
        assert!(sql::select_by_field(Sq, "items", f, 2, Some(0))
            .ends_with(r#"WHERE "tenant_id" = ?1 AND "name" = ?2"#));
        assert!(sql::count_in_scope(Sq, "items", f, 0).ends_with(r#"WHERE "tenant_id" = ?1"#));
        assert_eq!(Sq.identifier("literal$1"), r#""literal$1""#);
        assert_eq!(Sq.table("main.items"), r#""main"."items""#);
        Ok(())
    }
}
