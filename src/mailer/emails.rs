//! The emails Sharp-Account sends, rendered from `templates/email_templates/`.
//!
//! Works like the page views (see [`crate::shared::views`]) do: each struct is the data
//! one template may use, Askama compiles the templates during `cargo build`
//! (a typo in a field name is a build error), and `{{ value }}` in an `.html`
//! template is HTML-escaped automatically.
//!
//! Every email has two templates: `<name>.html` and `<name>.txt`, the
//! plain-text part. Askama does not HTML-escape `.txt` templates, which is
//! right for plain text.

use askama::Template;
use chrono::{Datelike, Utc};

use crate::{authentication::services::user::User, mailer::engine::Email};

#[derive(Template)]
#[template(path = "email_templates/welcome.html")]
struct WelcomeHtml<'a> {
    email: &'a str,
    account_url: &'a str,
    year: i32,
}

#[derive(Template)]
#[template(path = "email_templates/welcome.txt")]
struct WelcomeText<'a> {
    email: &'a str,
    account_url: &'a str,
    year: i32,
}

/// The email sent right after someone creates a Sharpnr account.
///
/// `account_url` is where the button leads (the `/account` page).
///
/// It deliberately does not greet the user by display name. The address is
/// not verified yet, so whoever signs up can make us send this email to any
/// inbox, and the display name is text they choose ("Your account is locked,
/// call …"). Leaving it out keeps our domain from delivering that text.
pub fn welcome(user: &User, account_url: &str) -> Result<Email, askama::Error> {
    let year = Utc::now().year();
    let html = WelcomeHtml {
        email: &user.email,
        account_url,
        year,
    }
    .render()?;
    let text = WelcomeText {
        email: &user.email,
        account_url,
        year,
    }
    .render()?;

    Ok(Email {
        to: user.email.clone(),
        subject: "Welcome to Sharpnr".to_owned(),
        html,
        text,
        kind: "welcome",
        user_id: user.id,
    })
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn user(email: &str) -> User {
        User {
            id: Uuid::now_v7(),
            email: email.into(),
            password_hash: "$argon2id$secret".into(),
            display_name: Some("Call +1 555 0100 now".into()),
            email_verified: false,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn welcome_email_links_to_the_account_in_both_parts() {
        let email = welcome(&user("new@example.com"), "https://account.sharpnr.com/").unwrap();

        assert_eq!(email.to, "new@example.com");
        assert_eq!(email.subject, "Welcome to Sharpnr");
        for body in [&email.html, &email.text] {
            assert!(body.contains("new@example.com"), "{body}");
            assert!(body.contains("https://account.sharpnr.com/"), "{body}");
        }
        assert!(
            email
                .html
                .contains(r#"href="https://account.sharpnr.com/""#)
        );
    }

    #[test]
    fn welcome_email_leaves_out_the_user_chosen_display_name() {
        let email = welcome(&user("new@example.com"), "https://account.sharpnr.com/").unwrap();
        assert!(!email.html.contains("555 0100"));
        assert!(!email.text.contains("555 0100"));
    }

    #[test]
    fn address_cannot_inject_markup() {
        // `normalize_email` allows `<` and `>`, so escaping has to hold here.
        let email = welcome(
            &user("<b>x</b>@example.com"),
            "https://account.sharpnr.com/",
        )
        .unwrap();
        assert!(!email.html.contains("<b>x</b>"), "{}", email.html);
    }
}
