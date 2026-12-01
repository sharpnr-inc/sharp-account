//! `GET /css/{file}`: the stylesheets for our HTML pages.
//!
//! The CSS sits next to its template (`templates/layouts/*.css`,
//! `templates/<feature>/*.css`) and is compiled
//! into the binary, like the favicon, so the server needs no static-file
//! directory. Serving it from our own origin (instead of inline `<style>`)
//! lets the CSP be `style-src 'self'` with no `'unsafe-inline'`.
//!
//! Only the files listed in [`STYLESHEETS`] exist; any other name is a 404,
//! so the path can never reach the filesystem.
//!
//! Templates link a stylesheet through [`href`], which adds a hash of the
//! file to the URL (`/css/base.css?v=1a2b3c4d5e`). The browser caches CSS for
//! an hour; without the hash, a deploy that changes a page's HTML and its CSS
//! together would show the new HTML with the old cached CSS until then.

use std::{collections::HashMap, sync::LazyLock};

use axum::{
    extract::Path,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::shared::secret::sha256;

/// Every stylesheet, by the name it is served under. The URL is flat
/// (`/css/signin.css`, not `/css/authentication/signin.css`), so names must
/// stay unique across the template folders.
const STYLESHEETS: &[(&str, &str)] = &[
    // Layouts
    ("base.css", include_str!("../../templates/layouts/base.css")),
    ("auth.css", include_str!("../../templates/layouts/auth.css")),
    (
        "dashboard.css",
        include_str!("../../templates/layouts/dashboard.css"),
    ),
    // authentication
    (
        "signup.css",
        include_str!("../../templates/authentication/signup.css"),
    ),
    (
        "signin.css",
        include_str!("../../templates/authentication/signin.css"),
    ),
    (
        "account.css",
        include_str!("../../templates/authentication/account.css"),
    ),
    (
        "profile.css",
        include_str!("../../templates/authentication/profile.css"),
    ),
    (
        "verify_email.css",
        include_str!("../../templates/authentication/verify_email.css"),
    ),
    // oauth
    (
        "consent.css",
        include_str!("../../templates/oauth/consent.css"),
    ),
    // developer
    (
        "developer.css",
        include_str!("../../templates/developer/developer.css"),
    ),
    // shared
    (
        "error.css",
        include_str!("../../templates/shared/error.css"),
    ),
];

/// File name → the first 10 hex digits of the SHA-256 of its contents.
/// Computed once, on first use.
static VERSIONS: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
    STYLESHEETS
        .iter()
        .map(|(name, css)| {
            let digest = sha256(css.as_bytes());
            let hex = digest[..5].iter().map(|b| format!("{b:02x}")).collect();
            (*name, hex)
        })
        .collect()
});

/// The URL a template links a stylesheet with, e.g. `/css/base.css?v=1a2b3c4d5e`.
///
/// The `v` value changes whenever the file's contents do, so the browser
/// fetches the new CSS instead of reusing its cached copy. [`stylesheet`]
/// ignores the query string; it is only there to make the URL new.
///
/// Called from templates as `{{ crate::api::stylesheets::href("base.css") }}`.
pub fn href(file: &str) -> String {
    match VERSIONS.get(file) {
        Some(version) => format!("/css/{file}?v={version}"),
        // Every call is a literal in a template, so this only happens on a
        // typo. Fail loudly in tests; in production, link the plain URL.
        None => {
            debug_assert!(false, "no stylesheet named {file:?} in STYLESHEETS");
            format!("/css/{file}")
        }
    }
}

pub async fn stylesheet(Path(file): Path<String>) -> Response {
    let Some((_, css)) = STYLESHEETS.iter().find(|(name, _)| *name == file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/css; charset=utf-8"),
            ),
            // Short enough that a deploy's new styles show up within the
            // hour, since the URLs carry no version.
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        *css,
    )
        .into_response()
}
