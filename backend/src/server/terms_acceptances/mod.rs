//! The record of each Terms of Service acceptance on Scanopy Cloud: one row per acceptance, with
//! the version accepted, the time, the user and their organization, the client IP address and the
//! method. Written in the same transaction as `users.terms_accepted_at`, and never updated or
//! deleted by the app; a row goes only when its user or organization is deleted.
//!
//! `Storable` rather than `Entity`: the server writes a row at sign-up or re-acceptance, and no
//! API reads or edits one.
pub mod r#impl;
pub mod service;
