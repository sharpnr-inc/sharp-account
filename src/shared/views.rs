//! Server-rendered HTML pages: what every page shares.
//!
//! The markup lives in `templates/` as ordinary `.html` files, rendered with
//! [Askama](https://crates.io/crates/askama). Templates are grouped like the
//! code: each feature's pages sit in `templates/<feature>/`, and the structs
//! that feed them in that feature's `views.rs`:
//!
//! * [`crate::authentication::views`]: sign-up, sign-in, the account dashboard,
//!   the profile, the email verification page
//! * [`crate::oauth::views`]: the consent screen
//! * [`crate::developer::views`]: the developer portal
//! * this module: the error page, [`render`], and helpers the layouts call
//!
//! Each struct is the data one template may use; Askama compiles the
//! templates during `cargo build`, so a typo in a field name is a build error
//! rather than a broken page.
//!
//! **Escaping is automatic.** `{{ value }}` in an `.html` template is
//! HTML-escaped, so a client name like `<script>…` can never become markup on
//! our sign-in pages. Nothing here needs a manual escape call, and nobody can
//! forget one.
//!
//! These pages are deliberately plain: no JavaScript and nothing loaded from
//! another origin. Styles are the `.css` files next to each template, served by
//! [`crate::api::stylesheets`], and the heading font is served by
//! [`crate::api::fonts`], which is what lets the Content-Security-Policy stay
//! at `default-src 'none'` plus `style-src 'self'` and `font-src 'self'` (see
//! [`crate::middlewares::security_headers`]).
//! They are the most security-sensitive screens in the product, so the less that runs on them,
//! the better.

use askama::Template;
use axum::{
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};

#[derive(Template)]
#[template(path = "shared/error.html")]
struct ErrorTemplate<'a> {
    title: &'a str,
    message: &'a str,
}

pub fn error_page(status: StatusCode, title: &str, message: &str) -> Response {
    render(status, ErrorTemplate { title, message })
}

/// Renders a template, falling back to a fixed page if rendering fails.
///
/// Templates are checked at compile time, so a failure here means something
/// like an allocation error rather than a broken template. We still never
/// panic in a request handler.
pub fn render(status: StatusCode, template: impl Template) -> Response {
    match template.render() {
        Ok(body) => (status, Html(body)).into_response(),
        Err(err) => {
            tracing::error!(error = %err, "failed to render a template");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html("<h1>Something went wrong</h1><p>Please try again in a moment.</p>"),
            )
                .into_response()
        }
    }
}

/// The first letter of `text`, upper-cased, for an avatar or icon tile
/// (`"kashif"` → `"K"`). `"?"` for an empty string.
///
/// Called from templates as `{{ crate::shared::views::initial(name) }}`.
pub fn initial(text: &str) -> String {
    match text.trim().chars().next() {
        Some(first) => first.to_uppercase().collect(),
        None => "?".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_is_the_upper_cased_first_letter() {
        assert_eq!(initial("kashif"), "K");
        assert_eq!(initial("  émile"), "É");
        assert_eq!(initial(""), "?");
    }
}
