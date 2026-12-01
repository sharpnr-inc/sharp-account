//! Sharpnr identities: who the user is and whether they are signed in.
//!
//! This module knows nothing about OAuth. It answers two questions that the
//! OAuth layer asks:
//!
//! * "Is this email/password correct?" → [`services::user::authenticate`]
//! * "Which user owns this browser?" → [`services::session::find_active`]
//!
//! It also serves the browser pages for Sharpnr accounts: sign-up (the root
//! page, `/`), sign-in, the account dashboard, the profile (display name,
//! secondary email), email verification links and logout.
//!
//! The one place it looks at OAuth data is the dashboard: it lists the apps a
//! user connected and registered ([`services::account`]). Everything else
//! points the other way: OAuth depends on this module.
//!
//! * [`routes`]: URL → handler table for this feature
//! * [`controllers`]: HTTP handlers for the pages
//! * [`dtos`]: form bodies the pages submit
//! * [`services`]: users, password hashing, sessions, the dashboard overview,
//!   profile changes, email verification
//! * [`repo`]: queries for `users`, `user_sessions` and
//!   `email_verification_tokens`
//! * [`models`]: SeaORM entities for those tables
//! * [`views`]: the page templates (`templates/authentication/`)

pub mod controllers;
pub mod dtos;
pub mod models;
pub mod repo;
pub mod routes;
pub mod services;
pub mod views;
