//! The pages for Sharpnr accounts, rendered from `templates/authentication/`:
//! sign-up (`/`), sign-in (`/signin`), the account dashboard (`/account`),
//! the profile (`/account/profile`) and the page an email verification link
//! opens (`/account/verify-email`).
//!
//! How templates, escaping and styles work is described in
//! [`crate::shared::views`].

use askama::Template;
use axum::{http::StatusCode, response::Response};

use crate::{
    authentication::services::{
        account::AccountOverview, email_verification::WhichEmail, session::Session, user::User,
    },
    oauth::services::{client::OAuthClient, consent::ConnectedApp},
    shared::views::render,
};

/// How many of the user's developer apps the dashboard lists by name.
const DASHBOARD_DEVELOPER_APPS: usize = 3;

#[derive(Template)]
#[template(path = "authentication/account.html")]
struct AccountTemplate<'a> {
    user: &'a User,
    csrf: &'a str,
    /// The session this request came from, marked "This browser".
    current_session: &'a Session,
    sessions: &'a [Session],
    connected_apps: &'a [ConnectedApp],
    /// The newest few of the user's developer apps.
    developer_apps: &'a [OAuthClient],
    developer_app_count: usize,
}

#[derive(Template)]
#[template(path = "authentication/profile.html")]
struct ProfileTemplate<'a> {
    user: &'a User,
    csrf: &'a str,
    notice: Option<&'a str>,
    /// Each card shows its own error, next to the form that caused it.
    name_error: Option<&'a str>,
    email_error: Option<&'a str>,
    secondary_error: Option<&'a str>,
    /// The name field's value: what was typed, after an error.
    display_name: &'a str,
    /// What was typed into the secondary email field, after an error in
    /// that form. `Some` also keeps the "Change address" panel open.
    secondary_email_input: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "authentication/verify_email.html")]
struct VerifyEmailTemplate<'a> {
    csrf: &'a str,
    token: &'a str,
    address: &'a str,
    secondary: bool,
}

#[derive(Template)]
#[template(path = "authentication/signin.html")]
struct SignInTemplate<'a> {
    csrf: &'a str,
    return_to: Option<&'a str>,
    /// `?return_to=…`, already percent-encoded, for the link to the sign-up
    /// page (`/`).
    return_to_query: String,
    email: &'a str,
    error: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "authentication/signup.html")]
struct SignUpTemplate<'a> {
    csrf: &'a str,
    return_to: Option<&'a str>,
    return_to_query: String,
    email: &'a str,
    display_name: &'a str,
    error: Option<&'a str>,
}

/// The account dashboard.
pub fn account_page(
    user: &User,
    current_session: &Session,
    overview: &AccountOverview,
    csrf: &str,
) -> Response {
    let developer_apps = &overview.developer_apps;
    render(
        StatusCode::OK,
        AccountTemplate {
            user,
            csrf,
            current_session,
            sessions: &overview.sessions,
            connected_apps: &overview.connected_apps,
            developer_apps: &developer_apps[..developer_apps.len().min(DASHBOARD_DEVELOPER_APPS)],
            developer_app_count: developer_apps.len(),
        },
    )
}

/// What the profile page shows besides the user: a notice after a saved
/// change, or an error with what was typed.
#[derive(Default)]
pub struct ProfileMessages<'a> {
    pub notice: Option<&'a str>,
    pub name_error: Option<&'a str>,
    pub email_error: Option<&'a str>,
    pub secondary_error: Option<&'a str>,
    pub display_name: Option<&'a str>,
    pub secondary_email_input: Option<&'a str>,
}

pub fn profile_page(
    status: StatusCode,
    user: &User,
    csrf: &str,
    messages: ProfileMessages<'_>,
) -> Response {
    let display_name = messages
        .display_name
        .or(user.display_name.as_deref())
        .unwrap_or("");
    render(
        status,
        ProfileTemplate {
            user,
            csrf,
            notice: messages.notice,
            name_error: messages.name_error,
            email_error: messages.email_error,
            secondary_error: messages.secondary_error,
            display_name,
            secondary_email_input: messages.secondary_email_input,
        },
    )
}

/// The page a verification link opens: one button that verifies `address`.
pub fn verify_email_page(csrf: &str, token: &str, address: &str, which: WhichEmail) -> Response {
    render(
        StatusCode::OK,
        VerifyEmailTemplate {
            csrf,
            token,
            address,
            secondary: which == WhichEmail::Secondary,
        },
    )
}

pub fn sign_in_page(
    status: StatusCode,
    csrf: &str,
    return_to: Option<&str>,
    email: &str,
    error: Option<&str>,
) -> Response {
    render(
        status,
        SignInTemplate {
            csrf,
            return_to,
            return_to_query: return_to_query(return_to),
            email,
            error,
        },
    )
}

pub fn sign_up_page(
    status: StatusCode,
    csrf: &str,
    return_to: Option<&str>,
    email: &str,
    display_name: &str,
    error: Option<&str>,
) -> Response {
    render(
        status,
        SignUpTemplate {
            csrf,
            return_to,
            return_to_query: return_to_query(return_to),
            email,
            display_name,
            error,
        },
    )
}

/// `?return_to=<path>`, percent-encoded, or `""` when there is no path.
pub fn return_to_query(return_to: Option<&str>) -> String {
    return_to
        .map(|path| {
            format!(
                "?{}",
                url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("return_to", path)
                    .finish()
            )
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use uuid::Uuid;

    use super::*;

    fn user() -> User {
        User {
            id: Uuid::now_v7(),
            email: "kashif@sharpnr.com".into(),
            password_hash: "$argon2id$secret".into(),
            display_name: None,
            email_verified: false,
            secondary_email: None,
            secondary_email_verified: false,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn body_of(template: impl Template) -> String {
        template.render().unwrap()
    }

    #[test]
    fn account_page_escapes_app_names_and_marks_this_browser() {
        let user = user();
        let session = |id| Session {
            id,
            user_id: user.id,
            session_token_hash: "hash".to_owned().into(),
            expires_at: Utc::now(),
            created_at: Utc::now(),
            revoked_at: None,
        };
        let current = session(Uuid::now_v7());
        let other = session(Uuid::now_v7());
        let hostile = r#""><script>alert("xss")</script>"#;

        let body = body_of(AccountTemplate {
            user: &user,
            csrf: "token",
            current_session: &current,
            sessions: &[current.clone(), other],
            connected_apps: &[ConnectedApp {
                name: hostile.to_owned(),
                permissions: vec!["See your email address".to_owned()],
                connected_at: Utc::now(),
            }],
            developer_apps: &[],
            developer_app_count: 0,
        });

        // The name appears as text and inside an aria-label attribute.
        assert!(!body.contains("<script>"), "{body}");
        assert!(!body.contains(r#""><script"#), "{body}");
        assert!(body.contains("See your email address"), "{body}");
        assert_eq!(body.matches("This browser").count(), 1, "{body}");
        assert_eq!(body.matches("Browser session").count(), 1, "{body}");
    }

    #[test]
    fn sign_in_page_carries_csrf_token_and_return_path() {
        let body = body_of(SignInTemplate {
            csrf: "csrf-value",
            return_to: Some("/oauth/authorize?client_id=abc"),
            return_to_query: return_to_query(Some("/oauth/authorize?client_id=abc")),
            email: "",
            error: Some("Invalid email or password."),
        });

        assert!(
            body.contains(r#"<input type="hidden" name="csrf_token" value="csrf-value""#),
            "{body}"
        );
        assert!(
            body.contains(r#"name="return_to" value="/oauth/authorize?client_id=abc"#),
            "{body}"
        );
        assert!(body.contains("Invalid email or password."), "{body}");
        assert!(
            body.contains(r#"href="/?return_to=%2Foauth%2Fauthorize"#),
            "{body}"
        );
    }
}
