//! Fixed SQLite revisioned-record operations; no caller-supplied SQL fragments.
use crate::{
    attrs::{Backend, RepoAttrs},
    fields::FieldInfo,
};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::{Ident, LitStr, Result};

pub fn generate(
    model: &Ident,
    table: &str,
    fields: &[FieldInfo],
    pk: &[usize],
    attrs: &RepoAttrs,
) -> Result<TokenStream> {
    if !attrs.revisioned {
        return Ok(quote! {});
    }
    let names = [
        "scope",
        "kind",
        "server_id",
        "channel_id",
        "message_id",
        "sequence",
        "revision",
        "tombstone",
        "payload_version",
        "payload",
    ];
    let valid_fields = fields.len() == names.len()
        && fields.iter().zip(names).all(|(f, name)| {
            let ty = &f.rust_type;
            let expected = if matches!(name, "scope" | "message_id" | "payload") {
                "Vec < u8 >"
            } else {
                "i64"
            };
            f.column_name == name
                && quote!(#ty).to_string() == expected
                && f.db_type.is_none()
                && !f.insert_skip
                && !f.update_skip
                && !f.returning
        });
    if attrs.backend != Backend::Sqlite
        || !attrs.scoped
        || attrs.partial
        || attrs.domain.is_some()
        || pk != [0, 1, 2, 3, 4]
        || !valid_fields
    {
        return Err(syn::Error::new_spanned(
            model,
            "revisioned requires SQLite scoped full model with PK(scope, kind, server_id, channel_id, message_id), Vec<u8> scope/message_id/payload and i64 sequence/revision/tombstone/payload_version",
        ));
    }
    let table = attrs.backend.table(table);
    let insert = LitStr::new(
        &format!(
            "INSERT INTO {table} (scope, kind, server_id, channel_id, message_id, sequence, revision, tombstone, payload_version, payload) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT(scope, kind, server_id, channel_id, message_id) DO UPDATE SET sequence=excluded.sequence, revision=excluded.revision, tombstone=excluded.tombstone, payload_version=excluded.payload_version, payload=excluded.payload WHERE ({table}.tombstone = 0 OR excluded.tombstone = 1) AND (excluded.revision > {table}.revision OR (excluded.revision = {table}.revision AND (excluded.tombstone, excluded.payload_version, excluded.payload, excluded.sequence) > ({table}.tombstone, {table}.payload_version, {table}.payload, {table}.sequence)))"
        ),
        Span::call_site(),
    );
    // Materialize the limited page before checking its byte budget. Oversized blobs
    // must not cross the driver boundary, even when the file has been corrupted.
    let select = LitStr::new(
        &format!(
            "WITH page AS MATERIALIZED (SELECT * FROM {table} WHERE scope=?1 AND kind=?2 AND server_id=?3 AND channel_id=?4 AND (?5 IS NULL OR (sequence, message_id) < (?5, ?6)) ORDER BY sequence DESC, message_id DESC LIMIT ?7) SELECT message_id AS \"message_id!\", sequence AS \"sequence!\", revision AS \"revision!\", tombstone AS \"tombstone!\", payload_version AS \"payload_version!\", length(payload) AS \"payload_bytes!: i64\", typeof(payload) AS \"payload_type!: String\", CASE WHEN length(payload) <= ?8 AND (SELECT total(length(payload)) FROM page) <= ?9 THEN payload ELSE X'' END AS \"payload!: Vec<u8>\" FROM page ORDER BY sequence DESC, message_id DESC"
        ),
        Span::call_site(),
    );
    let new = format_ident!("New{}", model);
    let page = format_ident!("{}PageRow", model);
    Ok(quote! {
        #[derive(Debug)]
        pub struct #page {
            pub message_id: Vec<u8>, pub sequence: i64, pub revision: i64,
            pub tombstone: i64, pub payload_version: i64, pub payload_bytes: i64,
            pub payload_type: String, pub payload: Vec<u8>,
        }
        impl #model {
            /// Deterministic revision merge: a tombstoned identity cannot become live.
            pub async fn upsert_revision<'e>(pool: impl sqlx::Executor<'e, Database = sqlx::Sqlite>, item: #new<'_>) -> sqlx::Result<()> {
                sqlx::query!(#insert, item.scope, item.kind, item.server_id, item.channel_id, item.message_id, item.sequence, item.revision, item.tombstone, item.payload_version, item.payload).execute(pool).await?;
                Ok(())
            }
            /// Exclusive descending keyset page with a bounded driver allocation.
            // Parameters mirror the checked SQL bindings; none is arbitrary SQL.
            #[allow(clippy::too_many_arguments)]
            pub async fn before_in_scope<'e>(pool: impl sqlx::Executor<'e, Database = sqlx::Sqlite>, scope: &[u8], kind: i64, server_id: i64, channel_id: i64, cursor_sequence: Option<i64>, cursor_id: Option<&[u8]>, limit: i64, max_payload_bytes: i64, max_page_bytes: i64) -> sqlx::Result<Vec<#page>> {
                if limit <= 0 || max_payload_bytes <= 0 || max_page_bytes <= 0 || cursor_sequence.is_some() != cursor_id.is_some() {
                    return Err(sqlx::Error::InvalidArgument("invalid revisioned page bounds".into()));
                }
                sqlx::query_as!(#page, #select, scope, kind, server_id, channel_id, cursor_sequence, cursor_id, limit, max_payload_bytes, max_page_bytes).fetch_all(pool).await
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{attrs::parse_repo_attrs, fields::collect, generate::expand};

    fn model() -> syn::DeriveInput {
        syn::parse_quote! {
            #[table("messages")] #[pk(scope, kind, server_id, channel_id, message_id)]
            #[repo(backend = "sqlite", scoped, revisioned)]
            struct Message {
                scope: Vec<u8>, kind: i64, server_id: i64, channel_id: i64,
                message_id: Vec<u8>, sequence: i64, revision: i64,
                tombstone: i64, payload_version: i64, payload: Vec<u8>,
            }
        }
    }

    #[test]
    fn special_operations_are_checked_and_scope_bound() -> Result<()> {
        let expanded = expand(model())?;
        let text = expanded.to_string();
        assert!(text.contains("sqlx :: query !"));
        assert!(text.contains("sqlx :: query_as !"));
        let file: syn::File = syn::parse2(expanded)?;
        let mut special = 0;
        for item in file.items {
            let syn::Item::Impl(item) = item else {
                continue;
            };
            let ty = &item.self_ty;
            if !quote!(#ty).to_string().starts_with("ScopedMessage") {
                continue;
            }
            for member in item.items {
                let syn::ImplItem::Fn(method) = member else {
                    continue;
                };
                if method.sig.ident != "upsert_revision" && method.sig.ident != "before_in_scope" {
                    continue;
                }
                special += 1;
                assert!(matches!(
                    method.sig.inputs.first(),
                    Some(syn::FnArg::Receiver(_))
                ));
                for input in method.sig.inputs.iter().skip(1) {
                    let syn::FnArg::Typed(input) = input else {
                        continue;
                    };
                    let pat = &input.pat;
                    assert_ne!(quote!(#pat).to_string(), "scope");
                }
                let body = &method.block;
                let body = quote!(#body).to_string();
                if method.sig.ident == "upsert_revision" {
                    assert!(body.contains("scope mismatch"));
                    assert!(body.find("scope mismatch") < body.find(". await"));
                } else {
                    assert!(body.contains("self . scope"));
                }
            }
        }
        assert_eq!(special, 2);
        Ok(())
    }

    #[test]
    fn unsupported_shapes_and_backends_fail_expansion() -> Result<()> {
        let input = model();
        let attrs = parse_repo_attrs(&input)?;
        let collected = collect(&input, &attrs)?;
        for invalid in [
            RepoAttrs {
                backend: Backend::Postgres,
                ..attrs.clone()
            },
            RepoAttrs {
                scoped: false,
                ..attrs.clone()
            },
            RepoAttrs {
                partial: true,
                ..attrs.clone()
            },
        ] {
            assert!(
                generate(
                    &input.ident,
                    "messages",
                    &collected.fields,
                    &collected.pk_indices,
                    &invalid
                )
                .is_err()
            );
        }
        assert!(generate(&input.ident, "messages", &collected.fields, &[0, 1], &attrs).is_err());
        assert!(
            generate(
                &input.ident,
                "messages",
                &collected.fields[..9],
                &collected.pk_indices,
                &attrs
            )
            .is_err()
        );
        Ok(())
    }
}
