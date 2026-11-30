//! Outgoing email.
//!
//! * [`engine`]: [`Mailer`] (queue an email) and the background worker that
//!   delivers queued email over SMTP
//! * [`emails`]: the emails we send, rendered from `templates/email_templates/`
//!
//! Sending an email from a handler is two calls:
//!
//! ```ignore
//! let email = emails::welcome(&user, &state.config.url("/account"))?;
//! state.mailer.send(email); // queued; returns immediately
//! ```
//!
//! Email is optional: without `SMTP_HOST` the server runs with
//! [`Mailer::disabled`], and `send` does nothing.

pub mod emails;
pub mod engine;

pub use engine::{Email, MailWorker, Mailer};
