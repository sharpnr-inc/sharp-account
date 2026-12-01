//! The consent screen, rendered from `templates/oauth/consent.html`.
//!
//! How templates, escaping and styles work is described in
//! [`crate::shared::views`].

use askama::Template;
use axum::{http::StatusCode, response::Response};

use crate::{
    authentication::services::user::User, oauth::repo::scopes::ScopeDescription,
    shared::views::render,
};

#[derive(Template)]
#[template(path = "oauth/consent.html")]
struct ConsentTemplate<'a> {
    csrf: &'a str,
    client_name: &'a str,
    user: &'a User,
    scopes: &'a [ScopeDescription],
    request_fields: &'a [(&'a str, &'a str)],
}

/// The consent screen.
///
/// `request_fields` are the original authorization parameters, re-submitted
/// as hidden fields so the consent POST can validate the request again.
pub fn consent_page(
    csrf: &str,
    client_name: &str,
    user: &User,
    scopes: &[ScopeDescription],
    request_fields: &[(&str, &str)],
) -> Response {
    render(
        StatusCode::OK,
        ConsentTemplate {
            csrf,
            client_name,
            user,
            scopes,
            request_fields,
        },
    )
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
    fn hostile_client_name_cannot_inject_markup() {
        // A client name is chosen by whoever registered the application.
        let body = body_of(ConsentTemplate {
            csrf: "token",
            client_name: r#"<script>alert("xss")</script>"#,
            user: &user(),
            scopes: &[],
            request_fields: &[],
        });

        assert!(!body.contains("<script>"), "{body}");
        // Askama writes numeric character references (`&#60;`); named
        // entities (`&lt;`) are equally valid, so accept either.
        assert!(
            body.contains("&#60;script&#62;") || body.contains("&lt;script&gt;"),
            "{body}"
        );
    }

    #[test]
    fn hidden_field_values_cannot_break_out_of_the_attribute() {
        // `state` is copied straight from the client's request.
        let body = body_of(ConsentTemplate {
            csrf: "token",
            client_name: "App",
            user: &user(),
            scopes: &[],
            request_fields: &[("state", "\"><script>")],
        });

        assert!(!body.contains(r#"value=""><script>"#), "{body}");
        assert!(!body.contains("<script>"), "{body}");
        assert!(
            body.contains(r#"value="&#34;&#62;&#60;script&#62;""#)
                || body.contains(r#"value="&quot;&gt;&lt;script&gt;""#),
            "{body}"
        );
    }
}
