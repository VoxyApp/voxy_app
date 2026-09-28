//! Генерация `impl From<DbUser> for User` + `into_domain` / `as_domain`.
//!
//! Активируется через `#[repo(domain(User))]` на структуре.
//!
//! Для каждого поля с `#[domain]`:
//!
//! 1. Применяется `#[db_type]` (если есть) — `FromDb::from_db` /
//!    `TryFromDb::try_from_db().unwrap_or_default()` для `safe`.
//! 2. Применяется `#[domain(convert = "...")]` (если есть) — поверх
//!    результата шага 1.
//! 3. Результат кладётся в `User.{name}` (или `User.{rename}`).
//!
//! Поля без `#[domain]` в `User` **не попадают**.
//!
//! Требуется хотя бы одно поле с `#[domain]` — валидируется в `collect()`.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Ident, Result};

use crate::attrs::RepoAttrs;
use crate::fields::{domain_fields, CollectedFields};

pub fn expand(
    struct_ident: &Ident,
    attrs: &RepoAttrs,
    collected: &CollectedFields,
) -> Result<TokenStream> {
    // Без #[repo(domain(...))] — ничего не генерируем.
    let Some(domain_path) = &attrs.domain else {
        return Ok(quote! {});
    };

    let domain_fields = domain_fields(&collected.fields);

    // collect() уже проверил, что domain_fields не пустой, но на всякий случай.
    if domain_fields.is_empty() {
        return Err(syn::Error::new_spanned(
            struct_ident,
            "`#[repo(domain(...))]` requires at least one field marked with `#[domain]`",
        ));
    }

    let field_inits = domain_fields.iter().map(|f| {
        let name = &f.rust_name;
        // Имя в домене: либо #[domain(rename = "...")], либо совпадает.
        let target = f.domain_rename.as_ref().unwrap_or(name);
        let expr = f.domain_field_expr();

        quote! { #target: #expr }
    });

    Ok(quote! {
        impl ::core::convert::From<#struct_ident> for #domain_path {
            fn from(db: #struct_ident) -> Self {
                #domain_path {
                    #(#field_inits),*
                }
            }
        }

        impl #struct_ident {
            /// Клонирует и конвертирует в домен.
            pub fn as_domain(&self) -> #domain_path {
                self.clone().into()
            }

            /// Поглощает и конвертирует в домен.
            pub fn into_domain(self) -> #domain_path {
                self.into()
            }
        }
    })
}
