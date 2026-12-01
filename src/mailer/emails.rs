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
use uuid::Uuid;

use crate::{
    authentication::services::{
        email_verification::{VERIFICATION_TTL, WhichEmail},
        user::User,
    },
    mailer::engine::Email,
};

#[derive(Template)]
#[template(path = "email_templates/welcome.html")]
struct WelcomeHtml<'a> {
    email: &'a str,
    verify_url: &'a str,
    ttl_hours: i64,
    year: i32,
}

#[derive(Template)]
#[template(path = "email_templates/welcome.txt")]
struct WelcomeText<'a> {
    email: &'a str,
    verify_url: &'a str,
    ttl_hours: i64,
    year: i32,
}

#[derive(Template)]
#[template(path = "email_templates/verify_email.html")]
struct VerifyEmailHtml<'a> {
    address: &'a str,
    link: &'a str,
    secondary: bool,
    ttl_hours: i64,
    year: i32,
}

#[derive(Template)]
#[template(path = "email_templates/verify_email.txt")]
struct VerifyEmailText<'a> {
    address: &'a str,
    link: &'a str,
    secondary: bool,
    ttl_hours: i64,
    year: i32,
}

/// The email sent right after someone creates a Sharpnr account.
///
/// `verify_url` is where the button leads: the first link that verifies the
/// address (see [`crate::authentication::services::email_verification`]).
///
/// It deliberately does not greet the user by display name. The address is
/// not verified yet, so whoever signs up can make us send this email to any
/// inbox, and the display name is text they choose ("Your account is locked,
/// call …"). Leaving it out keeps our domain from delivering that text.
pub fn welcome(user: &User, verify_url: &str) -> Result<Email, askama::Error> {
    let year = Utc::now().year();
    let ttl_hours = VERIFICATION_TTL.num_hours();
    let html = WelcomeHtml {
        email: &user.email,
        verify_url,
        ttl_hours,
        year,
    }
    .render()?;
    let text = WelcomeText {
        email: &user.email,
        verify_url,
        ttl_hours,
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

/// A link that verifies `address`, one of the addresses of account `user_id`.
///
/// Like [`welcome`], it carries no text the account holder chose. A
/// secondary address may be mistyped, so its email does not name the
/// account's primary address either.
pub fn verify_email(
    user_id: Uuid,
    address: &str,
    which: WhichEmail,
    link: &str,
) -> Result<Email, askama::Error> {
    let year = Utc::now().year();
    let ttl_hours = VERIFICATION_TTL.num_hours();
    let secondary = which == WhichEmail::Secondary;
    let html = VerifyEmailHtml {
        address,
        link,
        secondary,
        ttl_hours,
        year,
    }
    .render()?;
    let text = VerifyEmailText {
        address,
        link,
        secondary,
        ttl_hours,
        year,
    }
    .render()?;

    Ok(Email {
        to: address.to_owned(),
        subject: if secondary {
            "Verify your secondary email address"
        } else {
            "Verify your email address"
        }
        .to_owned(),
        html,
        text,
        kind: "verify_email",
        user_id,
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
            secondary_email: None,
            secondary_email_verified: false,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    const LINK: &str = "https://account.sharpnr.com/account/verify-email?token=abc";

    #[test]
    fn welcome_email_carries_the_verification_link_in_both_parts() {
        let email = welcome(&user("new@example.com"), LINK).unwrap();

        assert_eq!(email.to, "new@example.com");
        assert_eq!(email.subject, "Welcome to Sharpnr");
        for body in [&email.html, &email.text] {
            assert!(body.contains("new@example.com"), "{body}");
            assert!(body.contains(LINK), "{body}");
            assert!(body.contains("24 hours"), "{body}");
        }
        assert!(
            email.html.contains(&format!(r#"href="{LINK}""#)),
            "{}",
            email.html
        );
    }

    #[test]
    fn verification_email_names_the_address_and_carries_the_link() {
        let id = Uuid::now_v7();
        let email = verify_email(id, "me@example.com", WhichEmail::Primary, LINK).unwrap();

        assert_eq!(email.to, "me@example.com");
        assert_eq!(email.subject, "Verify your email address");
        assert_eq!(email.kind, "verify_email");
        assert_eq!(email.user_id, id);
        for body in [&email.html, &email.text] {
            assert!(body.contains("me@example.com"), "{body}");
            assert!(body.contains(LINK), "{body}");
            assert!(body.contains("you have a Sharpnr account"), "{body}");
        }
    }

    #[test]
    fn secondary_verification_email_does_not_claim_the_reader_has_an_account() {
        let email = verify_email(
            Uuid::now_v7(),
            "other@example.com",
            WhichEmail::Secondary,
            LINK,
        )
        .unwrap();

        assert_eq!(email.subject, "Verify your secondary email address");
        for body in [&email.html, &email.text] {
            assert!(body.contains("Confirm your secondary email"), "{body}");
            assert!(body.contains("added to a Sharpnr account"), "{body}");
            assert!(!body.contains("you have a Sharpnr account"), "{body}");
        }
    }

    #[test]
    fn welcome_email_leaves_out_the_user_chosen_display_name() {
        let email = welcome(&user("new@example.com"), LINK).unwrap();
        assert!(!email.html.contains("555 0100"));
        assert!(!email.text.contains("555 0100"));
    }

    #[test]
    fn address_cannot_inject_markup() {
        // `normalize_email` allows `<` and `>`, so escaping has to hold here.
        let email = welcome(&user("<b>x</b>@example.com"), LINK).unwrap();
        assert!(!email.html.contains("<b>x</b>"), "{}", email.html);

        let email = verify_email(
            Uuid::now_v7(),
            "<b>x</b>@example.com",
            WhichEmail::Secondary,
            LINK,
        )
        .unwrap();
        assert!(!email.html.contains("<b>x</b>"), "{}", email.html);
    }
}
