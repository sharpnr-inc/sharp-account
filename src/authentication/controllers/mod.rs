//! HTTP handlers for the authentication feature.
//!
//! * [`pages`]: sign-up, sign-in, the account dashboard, logout
//! * [`profile`]: the profile page and its forms
//! * [`email_verification`]: the link in a verification email

pub mod email_verification;
pub mod pages;
pub mod profile;
