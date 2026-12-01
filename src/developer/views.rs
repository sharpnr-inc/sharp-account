//! The developer portal pages, rendered from `templates/developer/`:
//! the app list, the new-app form and a single app.
//!
//! They sit in the signed-in dashboard (`layouts/dashboard.html`), like the
//! account and profile pages, so each template carries the user and a CSRF
//! token for the sidebar and its sign-out form ([`SignedIn`]).
//!
//! How templates, escaping and styles work is described in
//! [`crate::shared::views`].

use askama::Template;
use axum::{http::StatusCode, response::Response};

use crate::{
    authentication::services::user::User,
    developer::dtos::AppForm,
    oauth::{repo::scopes::ScopeDescription, services::client::OAuthClient},
    shared::views::render,
};

/// What the dashboard layout needs on every page: the signed-in user (shown
/// in the sidebar) and the CSRF token its sign-out form posts.
#[derive(Clone, Copy)]
pub struct SignedIn<'a> {
    pub user: &'a User,
    pub csrf: &'a str,
}

#[derive(Template)]
#[template(path = "developer/apps.html")]
struct DeveloperAppsTemplate<'a> {
    user: &'a User,
    csrf: &'a str,
    apps: &'a [OAuthClient],
    notice: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "developer/new.html")]
struct DeveloperNewAppTemplate<'a> {
    user: &'a User,
    csrf: &'a str,
    scopes: &'a [ScopeDescription],
    form: &'a AppForm,
    error: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "developer/app.html")]
struct DeveloperAppTemplate<'a> {
    user: &'a User,
    csrf: &'a str,
    issuer: &'a str,
    app: &'a OAuthClient,
    scopes: &'a [ScopeDescription],
    form: &'a AppForm,
    new_secret: Option<&'a str>,
    notice: Option<&'a str>,
    error: Option<&'a str>,
}

pub fn developer_apps_page(
    signed_in: SignedIn<'_>,
    apps: &[OAuthClient],
    notice: Option<&str>,
) -> Response {
    render(
        StatusCode::OK,
        DeveloperAppsTemplate {
            user: signed_in.user,
            csrf: signed_in.csrf,
            apps,
            notice,
        },
    )
}

pub fn developer_new_app_page(
    status: StatusCode,
    signed_in: SignedIn<'_>,
    scopes: &[ScopeDescription],
    form: &AppForm,
    error: Option<&str>,
) -> Response {
    render(
        status,
        DeveloperNewAppTemplate {
            user: signed_in.user,
            csrf: signed_in.csrf,
            scopes,
            form,
            error,
        },
    )
}

/// What the application page shows besides the application itself.
#[derive(Default)]
pub struct DeveloperAppMessages<'a> {
    /// A freshly created or rotated secret. This response is the only place
    /// it ever appears.
    pub new_secret: Option<&'a str>,
    pub notice: Option<&'a str>,
    pub error: Option<&'a str>,
}

pub fn developer_app_page(
    status: StatusCode,
    signed_in: SignedIn<'_>,
    issuer: &str,
    app: &OAuthClient,
    scopes: &[ScopeDescription],
    form: &AppForm,
    messages: DeveloperAppMessages<'_>,
) -> Response {
    render(
        status,
        DeveloperAppTemplate {
            user: signed_in.user,
            csrf: signed_in.csrf,
            issuer,
            app,
            scopes,
            form,
            new_secret: messages.new_secret,
            notice: messages.notice,
            error: messages.error,
        },
    )
}
