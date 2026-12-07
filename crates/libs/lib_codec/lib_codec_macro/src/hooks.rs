//! Вызовы `validate = f(self, поле, context)`: ссылки, fail-fast, типизированный код ошибки.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{spanned::Spanned, Error, Expr, Member, Result};

use crate::attrs::{Direction, Hook};
use crate::fields::{FieldSet, Style};

/// Токены проверок для одного направления.
///
/// * `place` — где лежит модель: `__model` при decode, `self` при encode;
/// * `fields` — поля модели (None у enum: там допустимы только `self`/`context`);
/// * `ctx` — есть ли `context = Ty` (тогда `context` разрешён только при decode).
pub fn calls(
    krate: &TokenStream2,
    label: &str,
    hooks: &[Hook],
    decode: bool,
    fields: Option<&FieldSet>,
    has_context: bool,
) -> Result<Vec<TokenStream2>> {
    let mut out = Vec::new();
    for h in hooks {
        let applies = if decode { h.on != Direction::Encode } else { h.on != Direction::Decode };
        let uses_context = h.call.args.iter().any(|a| matches!(a, Expr::Path(p) if p.path.is_ident("context")));
        if uses_context {
            if !has_context {
                return Err(Error::new(h.call.span(), "`context` requires `context = Type` on the model"));
            }
            if h.on != Direction::Decode {
                return Err(Error::new(h.call.span(), "hooks using `context` must declare `on = Decode`"));
            }
        }
        if !applies {
            continue;
        }
        let func = &h.call.func;
        let mut args = Vec::new();
        for arg in &h.call.args {
            let Expr::Path(p) = arg else {
                return Err(Error::new(arg.span(), "validate arguments must be `self`, `context` or field names"));
            };
            let Some(id) = p.path.get_ident() else {
                return Err(Error::new(arg.span(), "validate arguments must be `self`, `context` or field names"));
            };
            if id == "self" {
                args.push(if decode { quote!(&__model) } else { quote!(self) });
            } else if id == "context" {
                args.push(quote!(__ctx));
            } else if let Some(f) = fields.and_then(|fs| fs.list.iter().find(|f| f.binder == *id)) {
                if fields.map(|fs| fs.style) != Some(Style::Named) {
                    return Err(Error::new(id.span(), "field arguments need a struct with named fields"));
                }
                let Member::Named(m) = &f.member else {
                    return Err(Error::new(id.span(), "field arguments need named fields"));
                };
                args.push(if decode { quote!(&__model.#m) } else { quote!(&self.#m) });
            } else {
                return Err(Error::new(id.span(), "unknown validate argument"));
            }
        }
        let pos = if decode { quote!(r.position()) } else { quote!(w.len()) };
        out.push(quote! {
            if let ::core::result::Result::Err(e) = #func(#(#args),*) {
                return Err(#krate::WireError::new(
                    #krate::WireErrorKind::Validation(#krate::ValidationError::code(&e)),
                    #pos,
                ).in_model(#label));
            }
        });
    }
    Ok(out)
}
