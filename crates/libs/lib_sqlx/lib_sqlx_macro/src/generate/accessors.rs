//! Генерация акцессоров для полей с `#[db_type(...)]`.
//!
//! Для поля:
//!
//! ```ignore
//! #[db_type(ClientId)]
//! pub client_id: uuid::Uuid,
//! ```
//!
//! генерируется:
//!
//! ```ignore
//! #[inline]
//! pub fn client_id(&self) -> ClientId {
//!     ::lib_sqlx::FromDb::from_db(self.client_id)
//! }
//! ```
//!
//! Для `Option`-полей (без `safe`):
//!
//! ```ignore
//! #[db_type(UserId)]
//! pub user_id: Option<uuid::Uuid>,
//! ```
//!
//! генерируется:
//!
//! ```ignore
//! #[inline]
//! pub fn user_id(&self) -> Option<UserId> {
//!     ::lib_sqlx::FromDb::from_db(self.user_id)
//! }
//! ```
//!
//! Работает благодаря blanket-impl `FromDb<Option<U>> for Option<T>` в
//! `lib_sqlx_core`.
//!
//! Для поля с `safe`:
//!
//! ```ignore
//! #[db_type(Region, safe)]
//! pub region: i16,
//! ```
//!
//! генерируется:
//!
//! ```ignore
//! #[inline]
//! pub fn region(&self) -> Region {
//!     ::lib_sqlx::TryFromDb::try_from_db(self.region)
//!         .unwrap_or_default()
//! }
//! ```
//!
//! Для `Option` + `safe` семантика другая: ошибка **внутри** `Some`
//! превращается в `Some(T::default())`, а не в `None`:
//!
//! ```ignore
//! #[db_type(Region, safe)]
//! pub region: Option<i16>,
//! ```
//!
//! генерируется:
//!
//! ```ignore
//! #[inline]
//! pub fn region(&self) -> Option<Region> {
//!     self.region
//!         .map(|v| ::lib_sqlx::TryFromDb::try_from_db(v).unwrap_or_default())
//! }
//! ```
//!
//! Если поле помечено `#[no_accessor]` — акцессор не генерируется
//! (полезно, когда ручной impl уже существует).

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Ident, Result};

use crate::fields::FieldInfo;

pub fn generate(struct_ident: &Ident, fields: &[FieldInfo]) -> Result<TokenStream> {
    let accessors = fields
        .iter()
        .filter_map(|f| {
            f.db_type.as_ref()?;
            if f.no_accessor {
                return None;
            }

            let name = &f.rust_name;
            let out_ty = f.returning_type();
            let is_option = FieldInfo::is_option_type(&f.rust_type);

            let body = if f.db_type_uuid {
                quote! { ::lib_sqlx::FromDb::from_db(sqlx::types::Uuid::from_bytes(self.#name)) }
            } else { match (f.db_type_safe, is_option) {
                // (safe,     Option) → map + unwrap_or_default
                (true, true) => quote! {
                    self.#name
                        .map(|v| ::lib_sqlx::TryFromDb::try_from_db(v).unwrap_or_default())
                },
                // (safe,     T)      → unwrap_or_default
                (true, false) => quote! {
                    ::lib_sqlx::TryFromDb::try_from_db(self.#name)
                        .unwrap_or_default()
                },
                // (no safe,  _)      → FromDb (blanket работает и для Option)
                (false, _) => quote! {
                    ::lib_sqlx::FromDb::from_db(self.#name)
                },
            }};

            Some(quote! {
                #[inline]
                pub fn #name(&self) -> #out_ty {
                    #body
                }
            })
        })
        .collect::<Vec<_>>();

    if accessors.is_empty() {
        return Ok(quote! {});
    }

    Ok(quote! {
        impl #struct_ident {
            #(#accessors)*
        }
    })
}
