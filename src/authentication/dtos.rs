//! Form and query bodies submitted to the authentication pages.

use serde::Deserialize;

#[derive(Deserialize)]
pub struct ReturnToQuery {
    pub return_to: Option<String>,
}

/// Sign-in form body. No `Debug` derive: it contains a password.
#[derive(Deserialize)]
pub struct SignInForm {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    pub return_to: Option<String>,
    pub csrf_token: Option<String>,
}

/// Sign-up form body. No `Debug` derive: it contains a password.
#[derive(Deserialize)]
pub struct SignUpForm {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    pub display_name: Option<String>,
    pub return_to: Option<String>,
    pub csrf_token: Option<String>,
}

#[derive(Deserialize)]
pub struct CsrfForm {
    pub csrf_token: Option<String>,
}

/// `?notice=…`, set when a profile form redirects back to the page.
#[derive(Deserialize)]
pub struct NoticeQuery {
    pub notice: Option<String>,
}

/// The profile page's name form.
#[derive(Deserialize)]
pub struct NameForm {
    #[serde(default)]
    pub display_name: String,
    pub csrf_token: Option<String>,
}

/// The profile page's add/change secondary email form. No `Debug` derive:
/// it contains a password.
#[derive(Deserialize)]
pub struct SecondaryEmailForm {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    pub csrf_token: Option<String>,
}

/// `?token=…` on the link in a verification email.
#[derive(Deserialize)]
pub struct VerifyEmailQuery {
    pub token: Option<String>,
}

/// The "Verify email address" button on the page that link opens.
#[derive(Deserialize)]
pub struct VerifyEmailForm {
    pub token: Option<String>,
    pub csrf_token: Option<String>,
}
