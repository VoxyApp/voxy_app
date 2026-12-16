//! `#[derive(Codec)]` — единая схема модели → кодек, метаданные и тесты.
//!
//! Структура крейта:
//! * `attrs` — разбор атрибутов модели / варианта / поля;
//! * `fields` — общий `FieldSet`: один кодек полей для структур и вариантов enum;
//! * `model_struct`, `model_enum` — структуры и enum (`Integer`, `TaggedArray`, `NameMap`);
//! * `projection` — проекции (`of = ..`), `view` — byte-views (`input = ..`);
//! * `hooks` — `validate`; `tests_gen` — генерируемые тесты и отчёт покрытия.

mod attrs;
mod common;
mod fields;
mod flat;
mod flat_projection;
mod hooks;
mod model_enum;
mod model_struct;
mod projection;
mod tests_gen;
mod view;

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use syn::{parse_macro_input, Data, DeriveInput, Error};

#[proc_macro_derive(Codec, attributes(messagepack, codec))]
pub fn derive_codec(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input).unwrap_or_else(Error::into_compile_error).into()
}

fn expand(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let model = attrs::ModelAttrs::parse(input)?;
    match &input.data {
        Data::Struct(s) => model_struct::expand(input, &model, s),
        Data::Enum(e) => model_enum::expand(input, &model, e),
        Data::Union(_) => Err(Error::new(input_span(input), "Codec: unions are not supported")),
    }
}

fn input_span(input: &DeriveInput) -> proc_macro2::Span {
    input.ident.span()
}
