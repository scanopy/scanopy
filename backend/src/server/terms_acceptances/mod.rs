//! The record of each Terms of Service acceptance on Scanopy Cloud: one row per acceptance, with
//! the version accepted, the time, the user and their email, the organization and its name, the
//! client IP address and the method. Written in the same transaction as `users.terms_accepted_at`.
//!
//! A record outlives its user and organization as evidence of the agreement: deleting either
//! clears the id and keeps the copied email and name. The daily retention sweep
//! ([`service::TermsAcceptanceService::run_retention`]) deletes a record
//! [`service::TERMS_ACCEPTANCE_RETENTION`] after its user is deleted. Nothing else updates or
//! deletes one.
//!
//! `Storable` rather than `Entity`: the server writes a row at sign-up or re-acceptance, and no
//! API reads or edits one.
pub mod r#impl;
pub mod service;
