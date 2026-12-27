//! `#[derive(Trace)]` and `#[derive(Collected)]`.

use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use std::ffi::CString;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Index, Lit, LitCStr, Member};

/// The calls that trace each field without `#[trace(skip)]`.
fn fields(input: &DeriveInput) -> syn::Result<Vec<TokenStream>> {
  let Data::Struct(data) = &input.data else {
    return Err(syn::Error::new_spanned(
      input,
      "only a struct can be traced",
    ));
  };
  let mut calls = Vec::new();
  for (index, field) in data.fields.iter().enumerate() {
    let mut skip = false;
    for attribute in &field.attrs {
      if attribute.path().is_ident("trace") {
        attribute.parse_nested_meta(|meta| {
          if meta.path.is_ident("skip") {
            skip = true;
            Ok(())
          } else {
            Err(meta.error("expected `skip`"))
          }
        })?;
      }
    }
    if skip {
      continue;
    }
    let member = match &field.ident {
      Some(ident) => Member::Named(ident.clone()),
      None => Member::Unnamed(Index::from(index)),
    };
    // The span of the type, so that an error points at the field.
    calls.push(quote_spanned! {field.ty.span()=>
      ::yuzuko_core::trace::Trace::trace(&self.#member, visitor);
    });
  }
  Ok(calls)
}

pub(crate) fn derive_trace(input: &DeriveInput) -> syn::Result<TokenStream> {
  let name = &input.ident;
  let (generics, types, bounds) = input.generics.split_for_impl();
  let calls = fields(input)?;
  Ok(quote! {
    impl #generics ::yuzuko_core::trace::Trace for #name #types #bounds {
      fn trace(&self, visitor: &mut ::v8::cppgc::Visitor) {
        let _ = visitor;
        #(#calls)*
      }
    }
  })
}

pub(crate) fn derive_collected(
  input: &DeriveInput,
) -> syn::Result<TokenStream> {
  let name = &input.ident;
  let (generics, types, bounds) = input.generics.split_for_impl();
  let mut reported = None;
  for attribute in &input.attrs {
    if attribute.path().is_ident("collected") {
      attribute.parse_nested_meta(|meta| {
        if meta.path.is_ident("name") {
          reported = Some(match meta.value()?.parse::<Lit>()? {
            Lit::CStr(literal) => literal.value(),
            Lit::Str(literal) => CString::new(literal.value())
              .map_err(|_| meta.error("name contains a NUL"))?,
            _ => return Err(meta.error("expected a string")),
          });
          Ok(())
        } else {
          Err(meta.error("expected `name`"))
        }
      })?;
    }
  }
  let reported = match reported {
    Some(reported) => reported,
    None => CString::new(name.to_string())
      .map_err(|_| syn::Error::new_spanned(input, "name contains a NUL"))?,
  };
  let reported = LitCStr::new(&reported, name.span());
  let trace = derive_trace(input)?;
  Ok(quote! {
    #trace

    // Every field is traced, or says that it holds nothing to trace.
    unsafe impl #generics ::v8::cppgc::GarbageCollected
      for #name #types #bounds
    {
      fn trace(&self, visitor: &mut ::v8::cppgc::Visitor) {
        ::yuzuko_core::trace::Trace::trace(self, visitor);
      }

      fn get_name(&self) -> &'static ::std::ffi::CStr {
        #reported
      }
    }
  })
}
