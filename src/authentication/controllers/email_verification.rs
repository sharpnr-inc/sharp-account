//! The link in a verification email, and sending those emails.
//!
//! The rules (signed-in owner only, opening the link changes nothing) are in
//! [`crate::authentication::services::email_verification`]. Here:
//!
//! * `GET /account/verify-email?token=…` shows one "Verify" button
//! * `POST /account/verify-email` is that button
//! * [`send_link`] emails a link; the profile page and sign-up use it

use axum::{
    Form,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};

use crate::{
    AppState,
    authentication::{
        controllers::profile::PROFILE_PAGE,
        dtos::{VerifyEmailForm, VerifyEmailQuery},
        services::{
            email_verification::{self, ConfirmError, LinkCheck, NewLink, WhichEmail},
            user::User,
        },
        views,
    },
    config::Config,
    mailer::emails,
    middlewares::{
        auth::SignedInUser,
        csrf::{self, csrf_failure, with_csrf_cookie},
    },
    shared::{
        response::{internal_error, redirect},
        views::error_page,
    },
};

/// The path the emailed links point to.
pub const VERIFY_EMAIL_PAGE: &str = "/account/verify-email";

/// The absolute URL for a link's token, as it appears in the email.
pub fn link_url(config: &Config, token: &str) -> String {
    // Tokens are base64url, so they need no percent-encoding.
    config.url(&format!("{VERIFY_EMAIL_PAGE}?token={token}"))
}

/// Queues the email that carries `link`. Returns at once and never fails
/// the request: like the welcome email, delivery is best effort, and the
/// user can send another link from the profile page.
pub fn send_link(state: &AppState, user: &User, which: WhichEmail, link: &NewLink) {
    let url = link_url(&state.config, &link.token);
    match emails::verify_email(user.id, &link.address, which, &url) {
        Ok(email) => state.mailer.send(email),
        Err(err) => {
            tracing::error!(error = %err, user_id = %user.id, "cannot render the verification email")
        }
    }
}

/// `GET /account/verify-email?token=…`: the page a link opens.
///
/// Signed-out visitors are sent to sign in first. [`SignedInUser`] keeps the
/// whole URL, token included, as `return_to`, so they land back here.
pub async fn verify_email_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Query(query): Query<VerifyEmailQuery>,
) -> Response {
    let token = query.token.unwrap_or_default();
    match email_verification::check_link(&state.db, &user, &token).await {
        Ok(LinkCheck::Ready { address, which }) => {
            let csrf = csrf::issue(&headers, state.config.secure_cookies());
            let page = views::verify_email_page(&csrf.value, &token, &address, which);
            with_csrf_cookie(page, csrf)
        }
        Ok(LinkCheck::OtherAccount) => error_page(
            StatusCode::FORBIDDEN,
            "This link is for another account",
            "It was sent for a different Sharpnr account than the one you are signed in to. \
             Sign out, open the link again, and sign in to that account.",
        ),
        Ok(LinkCheck::Unusable) => unusable_link(),
        Err(err) => internal_error(err),
    }
}

/// `POST /account/verify-email`: the button on that page.
pub async fn verify_email(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Form(form): Form<VerifyEmailForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    let token = form.token.as_deref().unwrap_or_default();
    match email_verification::confirm(&state.db, &user, token).await {
        Ok(_) => redirect(&format!("{PROFILE_PAGE}?notice=email-verified")),
        Err(ConfirmError::Unusable) => unusable_link(),
        Err(ConfirmError::Internal(err)) => internal_error(err),
    }
}

fn unusable_link() -> Response {
    error_page(
        StatusCode::BAD_REQUEST,
        "This link no longer works",
        "It has expired, was already used, or is for an address that is no longer on your \
         account. You can send a new one from your profile.",
    )
}
