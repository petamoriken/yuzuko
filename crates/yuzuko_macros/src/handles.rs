//! `#[derive(Handles)]`, which lists the fields of a stream state for the
//! collector.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Fields};

pub(crate) fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
  let name = &input.ident;
  let (generics, types, bounds) = input.generics.split_for_impl();
  let Data::Struct(data) = &input.data else {
    return Err(syn::Error::new_spanned(input, "expected a struct"));
  };
  let Fields::Named(fields) = &data.fields else {
    return Err(syn::Error::new_spanned(input, "expected named fields"));
  };
  let mut calls = Vec::new();
  for (index, field) in fields.named.iter().enumerate() {
    let mut elsewhere = false;
    for attribute in &field.attrs {
      if attribute.path().is_ident("handle") {
        attribute.parse_nested_meta(|meta| {
          // `slot`: parked by name in `gc::park`. `strong`: never parked.
          if meta.path.is_ident("slot") || meta.path.is_ident("strong") {
            elsewhere = true;
            Ok(())
          } else {
            Err(meta.error("expected `slot` or `strong`"))
          }
        })?;
      }
    }
    if elsewhere {
      continue;
    }
    let member = &field.ident;
    let binding = format_ident!("field_{index}");
    // The span of the type, so that an error points at the field.
    calls.push(quote_spanned! {field.ty.span()=>
      let #binding = &mut self.#member;
      Handles::visit(#binding, visit);
    });
  }
  Ok(quote! {
    impl #generics Handles for #name #types #bounds {
      fn visit(&mut self, visit: &mut dyn FnMut(&mut dyn Parkable)) {
        let _ = &visit;
        #(#calls)*
      }
    }
  })
}
