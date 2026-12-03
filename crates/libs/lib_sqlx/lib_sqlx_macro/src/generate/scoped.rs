//! Bind the existing checked CRUD surface to one scope, without duplicating SQL.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{FnArg, Ident, Item, Pat, Result, Type};

use crate::{
    attrs::{IndexKind, RepoAttrs},
    fields::FieldInfo,
};

pub fn generate(
    model: &Ident,
    fields: &[FieldInfo],
    pk: &[usize],
    attrs: &RepoAttrs,
    methods: TokenStream,
) -> Result<TokenStream> {
    if !attrs.scoped {
        return Ok(quote! {});
    }
    if pk.len() < 2 {
        return Err(syn::Error::new_spanned(
            model,
            "scoped requires a composite primary key",
        ));
    }
    let scope = &fields[pk[0]];
    let scope_name = &scope.rust_name;
    let mut scope_ty: Type = syn::parse2(scope.public_param_type())?;
    scope_lifetime(&mut scope_ty);
    let bound = format_ident!("Scoped{}", model);
    let db = attrs.backend.database();
    let file: syn::File = syn::parse2(methods)?;
    let mut supported = vec![
        "find_by_pk".to_owned(),
        "exists_by_pk".to_owned(),
        "delete_by_pk".to_owned(),
        "find_all_in_scope".to_owned(),
        "count_in_scope".to_owned(),
        "insert".to_owned(),
        "update".to_owned(),
        "upsert_revision".to_owned(),
        "before_in_scope".to_owned(),
    ];
    for field in fields {
        if let Some(kind) = field.index_kind {
            let prefix = match kind {
                IndexKind::Unique => "find_by",
                IndexKind::Index => "find_all_by",
            };
            supported.push(format!("{prefix}_{}", field.column_name));
        }
    }
    let mut operations = Vec::new();
    for item in file.items {
        let Item::Impl(item) = item else { continue };
        for member in item.items {
            let syn::ImplItem::Fn(mut method) = member else {
                continue;
            };
            let name = &method.sig.ident;
            // Explicit allowlist: future raw methods must not silently become capabilities.
            if !supported.iter().any(|allowed| name == allowed) {
                continue;
            }
            let mutation = name == "insert" || name == "update" || name == "upsert_revision";
            let mut arguments = Vec::new();
            let mut inputs = syn::punctuated::Punctuated::new();
            inputs.push(syn::parse_quote!(self));
            for arg in method.sig.inputs.iter().skip(1) {
                let FnArg::Typed(arg) = arg else { continue };
                let Pat::Ident(pat) = &*arg.pat else { continue };
                let ident = &pat.ident;
                if ident == scope_name && !mutation {
                    arguments.push(quote! { self.scope });
                } else {
                    inputs.push(FnArg::Typed(arg.clone()));
                    arguments.push(quote! { #ident });
                }
            }
            let guard = if mutation {
                // Compare the actual database representations, not user-defined identity.
                let left = if scope.db_type.is_some() {
                    scope.db_bind_expr_param()
                } else {
                    // Public parameters and mutation models borrow strings/slices
                    // identically; SQL parameter binds add a reference only on one side.
                    quote! { #scope_name }
                };
                let right = scope.db_bind_expr_new();
                quote! {
                    let #scope_name = self.scope;
                    if #left != #right {
                        return Err(sqlx::Error::InvalidArgument("scope mismatch".into()));
                    }
                }
            } else {
                quote! {}
            };
            method.attrs.clear();
            if name == "before_in_scope" {
                method
                    .attrs
                    .push(syn::parse_quote!(#[allow(clippy::too_many_arguments)]));
            }
            method.sig.inputs = inputs;
            method.sig.generics = syn::Generics::default();
            // Self in a raw-row return type refers to the model, not this context.
            let output = &method.sig.output;
            method.sig.output = syn::parse2(replace_self(quote! { #output }, model))?;
            method.block = syn::parse2(quote! {{
                #guard
                #model::#name(self.executor, #(#arguments),*).await
            }})?;
            operations.push(method);
        }
    }
    Ok(quote! {
        /// Scope-bound checked CRUD. Operations consume a short-lived reborrow.
        pub struct #bound<'s, E> {
            executor: E,
            scope: #scope_ty,
            lifetime: ::core::marker::PhantomData<&'s ()>,
        }
        impl<E> ::core::fmt::Debug for #bound<'_, E> {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.debug_struct(stringify!(#bound)).finish_non_exhaustive()
            }
        }
        impl #model {
            /// Bind an authorized scope once. Does not authorize the scope itself.
            pub fn scoped<'s, E>(executor: E, scope: #scope_ty) -> #bound<'s, E> {
                #bound { executor, scope, lifetime: ::core::marker::PhantomData }
            }
        }
        impl<'s, 'e, E: sqlx::Executor<'e, Database = #db>> #bound<'s, E> {
            #(#operations)*
        }
        impl<'s, 'p> #bound<'s, &'p sqlx::Pool<#db>> {
            pub fn reborrow(&mut self) -> #bound<'s, &'p sqlx::Pool<#db>>
            where #scope_ty: Copy {
                #bound { executor: self.executor, scope: self.scope, lifetime: ::core::marker::PhantomData }
            }
        }
        impl<'s> #bound<'s, &mut <#db as sqlx::Database>::Connection> {
            pub fn reborrow(&mut self) -> #bound<'s, &mut <#db as sqlx::Database>::Connection>
            where #scope_ty: Copy {
                #bound { executor: &mut *self.executor, scope: self.scope, lifetime: ::core::marker::PhantomData }
            }
        }
    })
}

fn scope_lifetime(ty: &mut Type) {
    match ty {
        Type::Reference(reference) => {
            reference.lifetime = Some(syn::parse_quote!('s));
        }
        Type::Path(path) => {
            for segment in &mut path.path.segments {
                if let syn::PathArguments::AngleBracketed(args) = &mut segment.arguments {
                    for arg in &mut args.args {
                        if let syn::GenericArgument::Type(ty) = arg {
                            scope_lifetime(ty);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn replace_self(tokens: TokenStream, model: &Ident) -> TokenStream {
    tokens
        .into_iter()
        .map(|token| match token {
            proc_macro2::TokenTree::Ident(ident) if ident == "Self" => {
                proc_macro2::TokenTree::Ident(model.clone())
            }
            proc_macro2::TokenTree::Group(group) => proc_macro2::TokenTree::Group(
                proc_macro2::Group::new(group.delimiter(), replace_self(group.stream(), model)),
            ),
            other => other,
        })
        .collect()
}
