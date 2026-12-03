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
mod revisioned;
mod scoped;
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
    let crud = methods::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
    )?;
    let revisioned = revisioned::generate(
        &struct_ident,
        &table,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
    )?;
    let methods = quote! { #crud #revisioned };
    let scoped = scoped::generate(
        &struct_ident,
        &collected.fields,
        &collected.pk_indices,
        &attrs,
        methods.clone(),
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
        #scoped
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
        assert!(
            sql::select_by_field(Sq, "items", f, 2, Some(0))
                .ends_with(r#"WHERE "tenant_id" = ?1 AND "name" = ?2"#)
        );
        assert!(sql::count_in_scope(Sq, "items", f, 0).ends_with(r#"WHERE "tenant_id" = ?1"#));
        assert_eq!(Sq.identifier("literal$1"), r#""literal$1""#);
        assert_eq!(Sq.table("main.items"), r#""main"."items""#);
        Ok(())
    }
    #[test]
    fn scoped_capabilities_are_private_and_have_no_scope_argument() -> Result<()> {
        for backend in ["postgres", "sqlite"] {
            for partial in [false, true] {
                let extra = if partial {
                    quote! { #[repo(partial, domain(Domain))] }
                } else {
                    quote! {}
                };
                let domain = if partial {
                    quote! { #[domain] }
                } else {
                    quote! {}
                };
                let input = syn::parse2(quote! {
                    #[table("items")] #[pk(tenant_id, id)]
                    #[repo(backend = #backend, scoped)] #extra
                    struct Row {
                        #[db_type(Tenant)] tenant_id: i64,
                        id: i64,
                        #domain #[unique] name: String,
                        #[index] value: i64,
                    }
                })?;
                let expanded = expand(input)?;
                let text = expanded.to_string();
                assert!(!text.contains("E : Clone"));
                assert!(!text.contains("E : Copy"));
                let file: syn::File = syn::parse2(expanded)?;
                let mut found = false;
                let mut count = 0;
                for item in file.items {
                    match item {
                        syn::Item::Struct(item) if item.ident == "ScopedRow" => {
                            found = true;
                            assert!(
                                item.fields
                                    .iter()
                                    .all(|f| matches!(f.vis, syn::Visibility::Inherited))
                            );
                        }
                        syn::Item::Impl(item) => {
                            let ty = &item.self_ty;
                            if !quote! { #ty }.to_string().starts_with("ScopedRow") {
                                continue;
                            }
                            for member in item.items {
                                let syn::ImplItem::Fn(method) = member else {
                                    continue;
                                };
                                let name = method.sig.ident.to_string();
                                assert!(!matches!(
                                    name.as_str(),
                                    "executor" | "into_inner" | "find_all" | "find_filtered"
                                ));
                                assert!(!name.ends_with("_raw"));
                                if method.sig.asyncness.is_none() {
                                    continue;
                                }
                                count += 1;
                                assert!(matches!(
                                    method.sig.inputs.first(),
                                    Some(syn::FnArg::Receiver(_))
                                ));
                                for arg in method.sig.inputs.iter().skip(1) {
                                    let syn::FnArg::Typed(arg) = arg else {
                                        panic!("unexpected receiver")
                                    };
                                    let pat = &arg.pat;
                                    assert_ne!(quote! { #pat }.to_string(), "tenant_id");
                                    assert_ne!(quote! { #pat }.to_string(), "pool");
                                }
                                let body = &method.block;
                                let body = quote! { #body }.to_string();
                                if matches!(name.as_str(), "insert" | "update") {
                                    assert!(body.contains("scope mismatch"));
                                    assert!(body.find("scope mismatch") < body.find(". await"));
                                } else {
                                    assert!(body.contains("self . scope"));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                assert!(found);
                assert_eq!(count, if partial { 8 } else { 9 });
            }
        }
        let input = syn::parse_quote! {
            #[table("items")] #[pk(id)] #[repo(scoped)] struct Row { id: i64 }
        };
        assert!(expand(input).is_err());
        Ok(())
    }
    #[test]
    fn scoped_field_names_follow_columns_and_domain_renames_do_not_alias_sql() -> Result<()> {
        for backend in ["postgres", "sqlite"] {
            let input = syn::parse2(quote! {
                #[table("items")] #[pk(tenant_id, id)]
                #[repo(backend = #backend, scoped, domain(Domain))]
                struct Row {
                    tenant_id: i64,
                    id: i64,
                    #[domain(rename = "display_name")] #[unique] name: String,
                    #[domain(rename = "display_value")] #[index] value: i64,
                }
            })?;
            let attrs = parse_repo_attrs(&input)?;
            let mut collected = collect(&input, &attrs)?;
            assert_eq!(collected.fields[2].column_name, "name");
            assert_eq!(collected.fields[3].column_name, "value");
            let expanded = expand(input)?;
            let text = expanded.to_string();
            assert!(text.contains("display_name :"));
            assert!(text.contains("display_value :"));
            assert!(!text.contains("fn find_by_display_name"));
            assert!(!text.contains("fn find_all_by_display_value"));
            // No column-rename attribute exists today. Exercise the generator's
            // independent column metadata so its two method surfaces cannot drift.
            collected.fields[2].column_name = "stored_name".into();
            collected.fields[3].column_name = "stored_value".into();
            let model = syn::parse_quote!(Row);
            let crud = methods::generate(
                &model,
                "items",
                &collected.fields,
                &collected.pk_indices,
                &attrs,
            )?;
            let scoped = scoped::generate(
                &model,
                &collected.fields,
                &collected.pk_indices,
                &attrs,
                crud,
            )?;
            let file: syn::File = syn::parse2(scoped)?;
            let mut names = Vec::new();
            for item in file.items {
                let syn::Item::Impl(item) = item else {
                    continue;
                };
                for member in item.items {
                    let syn::ImplItem::Fn(method) = member else {
                        continue;
                    };
                    if method.sig.asyncness.is_some() {
                        names.push(method.sig.ident.to_string());
                        let body = &method.block;
                        let body = quote! { #body }.to_string();
                        if method.sig.ident == "find_by_stored_name" {
                            assert!(body.contains(
                                "Row :: find_by_stored_name (self . executor , self . scope , name)"
                            ));
                        }
                        if method.sig.ident == "find_all_by_stored_value" {
                            assert!(body.contains("Row :: find_all_by_stored_value (self . executor , self . scope , value)"));
                        }
                    }
                }
            }
            assert!(names.iter().any(|name| name == "find_by_stored_name"));
            assert!(names.iter().any(|name| name == "find_all_by_stored_value"));
            assert!(
                !names
                    .iter()
                    .any(|name| name == "find_by_name" || name == "find_all_by_value")
            );
        }
        Ok(())
    }
}
