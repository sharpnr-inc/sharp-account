//! Browser pages for Sharpnr accounts: sign-up (the root page), sign-in,
//! the account page and logout.

use axum::{
    Form,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::Response,
};

use crate::{
    AppState,
    authentication::{
        controllers::email_verification::link_url,
        dtos::{CsrfForm, ReturnToQuery, SignInForm, SignUpForm},
        services::{
            account, email_verification,
            session::{self, SESSION_COOKIE, SESSION_TTL},
            user::{self, NewAccount, SignUpError, User},
        },
        views,
    },
    mailer::emails,
    middlewares::{
        auth::{CurrentSession, SignedInSession},
        csrf::{self, csrf_failure, with_csrf_cookie},
    },
    pkg::cookie_manager,
    shared::response::{internal_error, redirect},
};

/// Where a browser goes after signing in or up when nothing asked for
/// another page.
pub const ACCOUNT_PAGE: &str = "/account";

/// `GET /account`: the signed-in user's dashboard (profile, connected apps,
/// signed-in browsers, developer apps).
///
/// Signed-out visitors are sent to `/signin?return_to=/account` by
/// [`SignedInSession`].
pub async fn account(
    State(state): State<AppState>,
    headers: HeaderMap,
    SignedInSession(session, user): SignedInSession,
) -> Response {
    let overview = match account::overview(&state.db, &user, &session).await {
        Ok(overview) => overview,
        Err(err) => return internal_error(err),
    };
    let csrf = csrf::issue(&headers, state.config.secure_cookies());
    let page = views::account_page(&user, &session, &overview, &csrf.value);
    with_csrf_cookie(page, csrf)
}

/// `GET /signin?return_to=/oauth/authorize?...`
///
/// Always shows the form, even to a signed-in user: the authorization
/// endpoint sends users here precisely when it needs a *fresh* sign-in
/// (`prompt=login`, `max_age`).
pub async fn sign_in_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ReturnToQuery>,
) -> Response {
    let csrf = csrf::issue(&headers, state.config.secure_cookies());
    let return_to = query.return_to.as_deref().map(safe_return_to);
    let page = views::sign_in_page(StatusCode::OK, &csrf.value, return_to, "", None);
    with_csrf_cookie(page, csrf)
}

/// `POST /signin`
pub async fn sign_in(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<SignInForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }

    let return_to = safe_return_to(form.return_to.as_deref().unwrap_or(ACCOUNT_PAGE));

    let user = match user::authenticate(&state.db, &form.email, form.password).await {
        Ok(Some(user)) => user,
        Ok(None) => {
            let csrf = csrf::issue(&headers, state.config.secure_cookies());
            // Same message for "no such account" and "wrong password".
            let page = views::sign_in_page(
                StatusCode::UNAUTHORIZED,
                &csrf.value,
                Some(return_to),
                &form.email,
                Some("Invalid email or password."),
            );
            return with_csrf_cookie(page, csrf);
        }
        Err(err) => return internal_error(err),
    };

    start_session(&state, &headers, &user, return_to).await
}

/// `GET /?return_to=/oauth/authorize?...`: the sign-up form, Sharp-Account's
/// root page.
///
/// A signed-in user who just opens the site is sent to their account page.
/// With a `return_to` the form is shown anyway: that visitor followed "Create
/// a Sharpnr account" from a sign-in page in the middle of an OAuth flow, and
/// wants a new account rather than the one they are signed in with.
pub async fn sign_up_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    CurrentSession(session): CurrentSession,
    Query(query): Query<ReturnToQuery>,
) -> Response {
    if session.is_some() && query.return_to.is_none() {
        return redirect(ACCOUNT_PAGE);
    }
    let csrf = csrf::issue(&headers, state.config.secure_cookies());
    let return_to = query.return_to.as_deref().map(safe_return_to);
    let page = views::sign_up_page(StatusCode::OK, &csrf.value, return_to, "", "", None);
    with_csrf_cookie(page, csrf)
}

/// `GET /signup`: the sign-up form's old address. Redirects to `/`, keeping
/// `return_to`, so existing links and bookmarks still work.
pub async fn old_sign_up_url(Query(query): Query<ReturnToQuery>) -> Response {
    let return_to = query.return_to.as_deref().map(safe_return_to);
    redirect(&format!("/{}", views::return_to_query(return_to)))
}

/// `POST /`
pub async fn sign_up(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<SignUpForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    let return_to = safe_return_to(form.return_to.as_deref().unwrap_or(ACCOUNT_PAGE));
    let display_name = form.display_name.clone().unwrap_or_default();

    let account = NewAccount {
        email: form.email.clone(),
        password: form.password,
        display_name: form.display_name,
    };
    let user = match user::sign_up(&state.db, account).await {
        Ok(user) => user,
        Err(SignUpError::Internal(err)) => return internal_error(err),
        Err(err) => {
            let csrf = csrf::issue(&headers, state.config.secure_cookies());
            let message = err.to_string();
            let page = views::sign_up_page(
                StatusCode::UNPROCESSABLE_ENTITY,
                &csrf.value,
                Some(return_to),
                &form.email,
                &display_name,
                Some(&message),
            );
            return with_csrf_cookie(page, csrf);
        }
    };

    send_welcome_email(&state, &user).await;
    start_session(&state, &headers, &user, return_to).await
}

/// Queues the welcome email, whose button is the first link that verifies
/// the new address.
///
/// Queued, not sent here: a slow or broken mail server never delays or fails
/// the sign-up. The worker in `mailer::engine` delivers it. A failure is
/// only logged; the user can send a verification link from their profile.
async fn send_welcome_email(state: &AppState, user: &User) {
    let link = match email_verification::start(&state.db, user.id, &user.email).await {
        Ok(link) => link,
        Err(err) => {
            tracing::error!(error = %err, user_id = %user.id, "cannot create the email verification link");
            return;
        }
    };
    match emails::welcome(user, &link_url(&state.config, &link.token)) {
        Ok(email) => state.mailer.send(email),
        Err(err) => {
            tracing::error!(error = %err, user_id = %user.id, "cannot render the welcome email")
        }
    }
}

/// `POST /logout`: ends the session and returns to the sign-up page.
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfForm>,
) -> Response {
    if !csrf::verify(&headers, form.csrf_token.as_deref()) {
        return csrf_failure();
    }
    if let Some(token) = cookie_manager::get(&headers, SESSION_COOKIE)
        && let Err(err) = session::revoke(&state.db, &token).await
    {
        return internal_error(err);
    }

    let mut response = redirect("/");
    response.headers_mut().append(
        header::SET_COOKIE,
        cookie_manager::clear(SESSION_COOKIE, state.config.secure_cookies()),
    );
    response
}

/// Creates a session cookie for `user` and redirects to `return_to`.
async fn start_session(
    state: &AppState,
    headers: &HeaderMap,
    user: &User,
    return_to: &str,
) -> Response {
    // Retire any previous session in this browser, so an old (possibly
    // attacker-planted) session token does not outlive a fresh sign-in.
    if let Some(old) = cookie_manager::get(headers, SESSION_COOKIE)
        && let Err(err) = session::revoke(&state.db, &old).await
    {
        return internal_error(err);
    }

    let token = match session::create(&state.db, user).await {
        Ok((token, _session)) => token,
        Err(err) => return internal_error(err),
    };

    let mut response = redirect(return_to);
    response.headers_mut().append(
        header::SET_COOKIE,
        cookie_manager::set(
            SESSION_COOKIE,
            &token,
            Some(SESSION_TTL),
            state.config.secure_cookies(),
        ),
    );
    response
}

/// Only allow redirects to paths on this server.
///
/// `return_to` arrives in a URL anyone can craft. Without this check,
/// `/signin?return_to=https://evil.example` would turn our sign-in page into
/// an open redirector that lends Sharpnr's credibility to phishing links.
/// `//evil.example` and `/\evil.example` are rejected too: browsers treat both
/// as links to another host. A rejected value becomes [`ACCOUNT_PAGE`].
pub fn safe_return_to(candidate: &str) -> &str {
    let is_local_path = candidate.starts_with('/')
        && !candidate.starts_with("//")
        && !candidate.contains('\\')
        && !candidate.chars().any(char::is_control);
    if is_local_path {
        candidate
    } else {
        ACCOUNT_PAGE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_to_accepts_local_paths_only() {
        assert_eq!(
            safe_return_to("/oauth/authorize?client_id=x"),
            "/oauth/authorize?client_id=x"
        );
        assert_eq!(safe_return_to("/"), "/");

        for bad in [
            "https://evil.example",
            "//evil.example",
            "/\\evil.example",
            "evil",
            "",
            "/a\nb",
        ] {
            assert_eq!(
                safe_return_to(bad),
                ACCOUNT_PAGE,
                "{bad:?} must be rejected"
            );
        }
    }
}
