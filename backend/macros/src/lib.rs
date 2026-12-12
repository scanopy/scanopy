//! Derive macros for the Scanopy server.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::{quote, quote_spanned};
use syn::{
    Attribute, Data, DeriveInput, Fields, LitStr, Type, parse_macro_input, spanned::Spanned,
    visit::Visit,
};

/// Implements `TelemetrySafe` (`crate::server::shared::telemetry`) when every field that
/// serializes is itself `TelemetrySafe`. Fields marked `#[serde(skip)]` or
/// `#[serde(skip_serializing)]` never serialize and are not checked.
///
/// Two kinds of field must say why they are safe with `#[telemetry(reason = "…")]`, and nothing
/// else may carry a reason:
/// - a field whose type contains `Disclosed<…>`, which is sent unchanged on purpose;
/// - a field with `#[serde(serialize_with = …)]` (or `with`), whose function decides what is
///   written, so its type is not checked.
#[proc_macro_derive(TelemetrySafe, attributes(telemetry))]
pub fn derive_telemetry_safe(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match telemetry_safe(&input) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

fn telemetry_safe(input: &DeriveInput) -> syn::Result<TokenStream2> {
    let fields: Vec<&Fields> = match &input.data {
        Data::Struct(data) => vec![&data.fields],
        Data::Enum(data) => data.variants.iter().map(|v| &v.fields).collect(),
        Data::Union(data) => {
            return Err(syn::Error::new(
                data.union_token.span(),
                "TelemetrySafe cannot be derived for a union",
            ));
        }
    };

    let mut bounds = Vec::new();
    for field in fields.into_iter().flat_map(|fields| fields.iter()) {
        let reason = telemetry_reason(&field.attrs)?;
        let serialization = serialization(&field.attrs)?;
        if serialization == Serialization::Skipped {
            continue;
        }
        let custom = serialization == Serialization::Custom;
        let disclosed = contains_disclosed(&field.ty);
        match (disclosed || custom, reason) {
            (true, None) if custom => {
                return Err(syn::Error::new(
                    field.ty.span(),
                    "a `serialize_with` field writes what its function writes: say why that is safe with #[telemetry(reason = \"…\")]",
                ));
            }
            (true, None) => {
                return Err(syn::Error::new(
                    field.ty.span(),
                    "a `Disclosed` field is sent unchanged: say why with #[telemetry(reason = \"…\")]",
                ));
            }
            (false, Some(reason)) => {
                return Err(syn::Error::new(
                    reason.span(),
                    "#[telemetry(reason)] only applies to a `Disclosed` or `serialize_with` field",
                ));
            }
            _ => {}
        }
        if custom {
            continue;
        }
        let ty = &field.ty;
        bounds.push(quote_spanned! {ty.span()=>
            #ty: crate::server::shared::telemetry::TelemetrySafe
        });
    }

    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let existing = where_clause.map(|w| {
        let predicates = &w.predicates;
        quote! { #predicates, }
    });
    Ok(quote! {
        impl #impl_generics crate::server::shared::telemetry::TelemetrySafe for #name #ty_generics
        where
            #existing
            #(#bounds,)*
        {}
    })
}

/// The non-empty reason in `#[telemetry(reason = "…")]`, if the field has one.
fn telemetry_reason(attrs: &[Attribute]) -> syn::Result<Option<LitStr>> {
    let mut reason = None;
    for attr in attrs.iter().filter(|a| a.path().is_ident("telemetry")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("reason") {
                let value: LitStr = meta.value()?.parse()?;
                if value.value().trim().is_empty() {
                    return Err(meta.error("the reason must not be empty"));
                }
                reason = Some(value);
                Ok(())
            } else {
                Err(meta.error("expected `reason = \"…\"`"))
            }
        })?;
    }
    Ok(reason)
}

#[derive(PartialEq, Eq)]
enum Serialization {
    /// Serialized by its type's `Serialize`.
    Derived,
    /// Never serialized.
    Skipped,
    /// Serialized by a function named in `serialize_with` or `with`.
    Custom,
}

/// How serde serializes the field.
fn serialization(attrs: &[Attribute]) -> syn::Result<Serialization> {
    let mut skipped = false;
    let mut custom = false;
    for attr in attrs.iter().filter(|a| a.path().is_ident("serde")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("skip") || meta.path.is_ident("skip_serializing") {
                skipped = true;
            } else if meta.path.is_ident("serialize_with") || meta.path.is_ident("with") {
                custom = true;
                let _: syn::Expr = meta.value()?.parse()?;
            } else if meta.input.peek(syn::Token![=]) {
                // Consume `key = value` pairs this macro doesn't read.
                let _: syn::Expr = meta.value()?.parse()?;
            } else if meta.input.peek(syn::token::Paren) {
                let _content;
                syn::parenthesized!(_content in meta.input);
            }
            Ok(())
        })?;
    }
    Ok(if skipped {
        Serialization::Skipped
    } else if custom {
        Serialization::Custom
    } else {
        Serialization::Derived
    })
}

/// Whether `Disclosed` names a type anywhere in `ty`, e.g. `Option<Disclosed<String>>`.
fn contains_disclosed(ty: &Type) -> bool {
    struct Finder(bool);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_path_segment(&mut self, segment: &'ast syn::PathSegment) {
            if segment.ident == "Disclosed" {
                self.0 = true;
            }
            syn::visit::visit_path_segment(self, segment);
        }
    }
    let mut finder = Finder(false);
    finder.visit_type(ty);
    finder.0
}
