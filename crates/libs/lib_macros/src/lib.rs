//! Proc-macro-атрибуты для тестов.

use proc_macro::TokenStream;
use quote::quote;
use syn::{ItemFn, parse_macro_input};

/// Тест, который работает и на native, и на wasm32.
///
/// - native (`not(target_arch = "wasm32")`) → `#[test]`
/// - wasm32 (`target_arch = "wasm32")`     → `#[wasm_bindgen_test]`
///
/// # Пример
///
/// ```ignore
/// #[target_test]
/// fn my_test() {
///     assert_eq!(1 + 1, 2);
/// }
/// ```
#[proc_macro_attribute]
pub fn target_test(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as ItemFn);
    quote! {
        #[cfg_attr(not(target_arch = "wasm32"), test)]
        #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
        #input
    }
    .into()
}

/// Async-тест, который работает и на native, и на wasm32.
///
/// - native (`not(target_arch = "wasm32")`) → `#[tokio::test]`
/// - wasm32 (`target_arch = "wasm32")`     → `#[wasm_bindgen_test]` на `async fn`
///
/// # Ограничения на wasm
///
/// `wasm_bindgen_test` поллит `Future` до завершения. Это работает для
/// `tokio::sync`-примитивов (channels, oneshot, mutex, semaphore) — они
/// не требуют tokio-runtime. Но:
///
/// - `tokio::time` (sleep, timeout) — **не работает** (нужен таймер-драйвер)
/// - `tokio::spawn`                — **не работает** (нужен runtime)
/// - `tokio::net`                  — **не работает**
///
/// Если на wasm нужны таймеры/спавн — используй `tokio_with_wasm` runtime
/// напрямую или оборачивай тест вручную.
///
/// # Пример
///
/// ```ignore
/// #[tokio_target_test]
/// async fn channel_roundtrip() {
///     let (tx, rx) = tokio::sync::oneshot::channel();
///     tx.send(42).unwrap();
///     assert_eq!(rx.await.unwrap(), 42);
/// }
/// ```
///
/// # Паникует при компиляции
///
/// Если функция не `async fn` — макрос вернёт `compile_error!`.
#[proc_macro_attribute]
pub fn tokio_target_test(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let input = parse_macro_input!(item as ItemFn);

    if input.sig.asyncness.is_none() {
        return syn::Error::new_spanned(&input.sig, "#[tokio_target_test] requires an `async fn`")
            .to_compile_error()
            .into();
    }

    quote! {
        #[cfg_attr(not(target_arch = "wasm32"), tokio::test)]
        #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
        #input
    }
    .into()
}
