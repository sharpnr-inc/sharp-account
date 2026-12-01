//! The profile page (`/account/profile`): display name, primary email and
//! secondary email.
//!
//! Each form posts to its own route here. On success the handler redirects
//! back to the page with a `?notice=` (post/redirect/get, so reloading does
//! not submit the form again); on an error it renders the page again, with
//! the message in the card whose form caused it.

use axum::{
    Form,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};

use crate::{
    AppState,
    authentication::{
        controllers::email_verification::send_link,
        dtos::{CsrfForm, NameForm, NoticeQuery, SecondaryEmailForm},
        services::{
            email_verification::{self, RequestError, WhichEmail},
            profile::{self, ProfileError},
            user::User,
        },
        views::{self, ProfileMessages},
    },
    middlewares::{
        auth::SignedInUser,
        csrf::{self, csrf_failure, with_csrf_cookie},
    },
    shared::response::{internal_error, redirect},
};

pub const PROFILE_PAGE: &str = "/account/profile";

/// `GET /account/profile`
pub async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Query(query): Query<NoticeQuery>,
) -> Response {
    // Only known values produce a message, so a crafted URL cannot put
    // arbitrary text on the page.
    let notice = match query.notice.as_deref() {
        Some("name-saved") => Some("Your name was saved."),
        Some("verification-sent") => Some("Verification email sent. Check your inbox."),
        Some("secondary-added") => {
            Some("Secondary email saved. We sent it a link to verify the address.")
        }
        Some("secondary-removed") => Some("Secondary email removed."),
        Some("email-verified") => Some("Email address verified."),
        _ => None,
    };
    let messages = ProfileMessages {
        notice,
        ..ProfileMessages::default()
    };
    page(&state, &headers, StatusCode::OK, &user, messages)
}

/// `POST /account/profile/name`
pub async fn update_name(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Form(form): Form<NameForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    match profile::update_display_name(&state.db, &user, &form.display_name).await {
        Ok(()) => saved("name-saved"),
        Err(ProfileError::Internal(err)) => internal_error(err),
        Err(err) => {
            let message = err.to_string();
            let messages = ProfileMessages {
                name_error: Some(&message),
                display_name: Some(&form.display_name),
                ..ProfileMessages::default()
            };
            page(
                &state,
                &headers,
                StatusCode::UNPROCESSABLE_ENTITY,
                &user,
                messages,
            )
        }
    }
}

/// `POST /account/profile/email/send-verification`
pub async fn send_email_verification(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Form(form): Form<CsrfForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    // Already verified (in another tab, say): nothing to send.
    if user.email_verified {
        return redirect(PROFILE_PAGE);
    }
    match email_verification::request(&state.db, user.id, &user.email).await {
        Ok(link) => {
            send_link(&state, &user, WhichEmail::Primary, &link);
            saved("verification-sent")
        }
        Err(RequestError::Limited(limit)) => {
            let message = limit.to_string();
            let messages = ProfileMessages {
                email_error: Some(&message),
                ..ProfileMessages::default()
            };
            page(
                &state,
                &headers,
                StatusCode::TOO_MANY_REQUESTS,
                &user,
                messages,
            )
        }
        Err(RequestError::Internal(err)) => internal_error(err),
    }
}

/// `POST /account/profile/secondary-email`: add or change it. Needs the
/// account password (see [`profile::set_secondary_email`]).
pub async fn set_secondary_email(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Form(form): Form<SecondaryEmailForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    match profile::set_secondary_email(&state.db, &user, &form.email, form.password).await {
        Ok(link) => {
            send_link(&state, &user, WhichEmail::Secondary, &link);
            saved("secondary-added")
        }
        Err(ProfileError::Internal(err)) => internal_error(err),
        Err(err) => {
            let status = match err {
                ProfileError::Limited(_) => StatusCode::TOO_MANY_REQUESTS,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            let message = err.to_string();
            // The password is never sent back; the address is, so the user
            // can fix a typo.
            let messages = ProfileMessages {
                secondary_error: Some(&message),
                secondary_email_input: Some(&form.email),
                ..ProfileMessages::default()
            };
            page(&state, &headers, status, &user, messages)
        }
    }
}

/// `POST /account/profile/secondary-email/send-verification`
pub async fn send_secondary_email_verification(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Form(form): Form<CsrfForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    // Removed or verified in another tab: nothing to send.
    let address = match &user.secondary_email {
        Some(address) if !user.secondary_email_verified => address,
        _ => return redirect(PROFILE_PAGE),
    };
    match email_verification::request(&state.db, user.id, address).await {
        Ok(link) => {
            send_link(&state, &user, WhichEmail::Secondary, &link);
            saved("verification-sent")
        }
        Err(RequestError::Limited(limit)) => {
            let message = limit.to_string();
            let messages = ProfileMessages {
                secondary_error: Some(&message),
                ..ProfileMessages::default()
            };
            page(
                &state,
                &headers,
                StatusCode::TOO_MANY_REQUESTS,
                &user,
                messages,
            )
        }
        Err(RequestError::Internal(err)) => internal_error(err),
    }
}

/// `POST /account/profile/secondary-email/remove`
pub async fn remove_secondary_email(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInUser(user): SignedInUser,
    Form(form): Form<CsrfForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    if user.secondary_email.is_none() {
        return redirect(PROFILE_PAGE);
    }
    match profile::remove_secondary_email(&state.db, &user).await {
        Ok(()) => saved("secondary-removed"),
        Err(err) => internal_error(err),
    }
}

/// Back to the profile page with a notice (one of those in [`show`]).
fn saved(notice: &str) -> Response {
    redirect(&format!("{PROFILE_PAGE}?notice={notice}"))
}

fn page(
    state: &AppState,
    headers: &HeaderMap,
    status: StatusCode,
    user: &User,
    messages: ProfileMessages<'_>,
) -> Response {
    let csrf = csrf::issue(headers, state.config.secure_cookies());
    let page = views::profile_page(status, user, &csrf.value, messages);
    with_csrf_cookie(page, csrf)
}
