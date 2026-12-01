//! The developer portal pages, rendered from `templates/developer/`:
//! the app list, the new-app form and a single app.
//!
//! How templates, escaping and styles work is described in
//! [`crate::shared::views`].

use askama::Template;
use axum::{http::StatusCode, response::Response};

use crate::{
    developer::dtos::AppForm,
    oauth::{repo::scopes::ScopeDescription, services::client::OAuthClient},
    shared::views::render,
};

#[derive(Template)]
#[template(path = "developer/apps.html")]
struct DeveloperAppsTemplate<'a> {
    apps: &'a [OAuthClient],
    notice: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "developer/new.html")]
struct DeveloperNewAppTemplate<'a> {
    csrf: &'a str,
    scopes: &'a [ScopeDescription],
    form: &'a AppForm,
    error: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "developer/app.html")]
struct DeveloperAppTemplate<'a> {
    csrf: &'a str,
    issuer: &'a str,
    app: &'a OAuthClient,
    scopes: &'a [ScopeDescription],
    form: &'a AppForm,
    new_secret: Option<&'a str>,
    notice: Option<&'a str>,
    error: Option<&'a str>,
}

pub fn developer_apps_page(apps: &[OAuthClient], notice: Option<&str>) -> Response {
    render(StatusCode::OK, DeveloperAppsTemplate { apps, notice })
}

pub fn developer_new_app_page(
    status: StatusCode,
    csrf: &str,
    scopes: &[ScopeDescription],
    form: &AppForm,
    error: Option<&str>,
) -> Response {
    render(
        status,
        DeveloperNewAppTemplate {
            csrf,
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
    csrf: &str,
    issuer: &str,
    app: &OAuthClient,
    scopes: &[ScopeDescription],
    form: &AppForm,
    messages: DeveloperAppMessages<'_>,
) -> Response {
    render(
        status,
        DeveloperAppTemplate {
            csrf,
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
