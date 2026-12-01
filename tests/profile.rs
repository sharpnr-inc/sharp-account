//! Integration tests: the profile page, display name, secondary email and
//! email verification.

mod common;

use axum::http::StatusCode;
use common::{
    Browser, PASSWORD, TestApp, authorize_and_approve, authorize_uri, exchange_code, new_pkce,
};
use sharp_account::mailer::Email;
use sqlx::PgPool;

/// The path of the verification link in an email, e.g.
/// `/account/verify-email?token=…`.
fn link_in(email: &Email) -> String {
    let start = email
        .text
        .find("/account/verify-email?token=")
        .unwrap_or_else(|| panic!("no verification link in {}", email.text));
    email.text[start..]
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned()
}

/// The one email queued since the last call.
fn only_email(app: &TestApp) -> Email {
    let mut emails = app.sent_emails();
    assert_eq!(emails.len(), 1, "{emails:?}");
    emails.remove(0)
}

async fn signed_in<'a>(app: &'a TestApp, email: &str) -> Browser<'a> {
    app.create_user(email).await;
    let mut browser = Browser::new(app);
    browser.sign_in(email, None).await;
    browser
}

/// The CSRF token from the profile page. Every form on it carries the same.
async fn csrf(browser: &mut Browser<'_>) -> String {
    let page = browser.get("/account/profile").await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    page.hidden_field("csrf_token").unwrap()
}

async fn user_row(app: &TestApp, email: &str) -> (Option<String>, bool, Option<String>, bool) {
    sqlx::query_as(
        "SELECT display_name, email_verified, secondary_email, secondary_email_verified \
         FROM users WHERE email = $1",
    )
    .bind(email)
    .fetch_one(app.db())
    .await
    .unwrap()
}

#[sqlx::test]
async fn profile_page_requires_sign_in(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/account/profile").await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(
        response.location(),
        "/signin?return_to=%2Faccount%2Fprofile"
    );
}

#[sqlx::test]
async fn profile_page_shows_the_account_in_the_dashboard(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = signed_in(&app, "user@example.com").await;

    let page = browser.get("/account/profile").await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(r#"href="/css/dashboard.css?v="#));
    assert!(page.body.contains(r#"href="/css/profile.css?v="#));
    assert!(
        page.body
            .contains(r#"<a href="/account/profile" aria-current="page">"#),
        "the sidebar marks Profile as the current page"
    );
    assert!(page.body.contains("user@example.com"));
    assert!(page.body.contains(r#"value="Test User""#));
    assert!(page.body.contains("Not verified"));
    assert!(page.body.contains("Send verification email"));
    assert!(page.body.contains("Add secondary email"));

    // The dashboard links here.
    let account = browser.get("/account").await;
    assert!(account.body.contains(r#"href="/account/profile""#));
}

#[sqlx::test]
async fn display_name_can_be_changed_and_cleared(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = signed_in(&app, "user@example.com").await;
    let token = csrf(&mut browser).await;

    let saved = browser
        .post_form(
            "/account/profile/name",
            &[("csrf_token", &token), ("display_name", "  Kashif  ")],
        )
        .await;
    assert_eq!(saved.status, StatusCode::SEE_OTHER);
    assert_eq!(saved.location(), "/account/profile?notice=name-saved");
    assert_eq!(
        user_row(&app, "user@example.com").await.0.as_deref(),
        Some("Kashif")
    );
    let page = browser.get(saved.location()).await;
    assert!(page.body.contains("Your name was saved."));
    assert!(page.body.contains(r#"<span class="me-name">Kashif</span>"#));

    // Too long: refused, and the page keeps what was typed.
    let long = "x".repeat(101);
    let refused = browser
        .post_form(
            "/account/profile/name",
            &[("csrf_token", &token), ("display_name", &long)],
        )
        .await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(refused.body.contains("at most 100 characters"));
    assert!(refused.body.contains(&format!(r#"value="{long}""#)));
    assert_eq!(
        user_row(&app, "user@example.com").await.0.as_deref(),
        Some("Kashif")
    );

    // Blank removes the name.
    browser
        .post_form(
            "/account/profile/name",
            &[("csrf_token", &token), ("display_name", "   ")],
        )
        .await;
    assert_eq!(user_row(&app, "user@example.com").await.0, None);
}

#[sqlx::test]
async fn profile_forms_require_a_csrf_token(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = signed_in(&app, "user@example.com").await;

    for (path, form) in [
        ("/account/profile/name", vec![("display_name", "Evil")]),
        (
            "/account/profile/secondary-email",
            vec![("email", "evil@example.com"), ("password", PASSWORD)],
        ),
        ("/account/profile/email/send-verification", vec![]),
    ] {
        let response = browser.post_form(path, &form).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN, "{path}");
    }
    let (name, _, secondary, _) = user_row(&app, "user@example.com").await;
    assert_eq!(name.as_deref(), Some("Test User"));
    assert_eq!(secondary, None);
    assert!(app.sent_emails().is_empty());
}

#[sqlx::test]
async fn welcome_link_verifies_the_primary_email_and_apps_see_it(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = Browser::new(&app);
    let page = browser.get("/").await;
    browser
        .submit(
            &page,
            "/",
            &[("email", "new@example.com"), ("password", PASSWORD)],
        )
        .await;
    let link = link_in(&only_email(&app));

    // Opening the link only shows a page: link scanners open links too.
    let confirm = browser.get(&link).await;
    assert_eq!(confirm.status, StatusCode::OK, "{}", confirm.body);
    assert!(confirm.body.contains("new@example.com"));
    assert!(confirm.body.contains(r#"action="/account/verify-email""#));
    assert!(!user_row(&app, "new@example.com").await.1);

    let verified = browser.submit(&confirm, "/account/verify-email", &[]).await;
    assert_eq!(verified.status, StatusCode::SEE_OTHER);
    assert_eq!(
        verified.location(),
        "/account/profile?notice=email-verified"
    );
    assert!(user_row(&app, "new@example.com").await.1);
    let profile = browser.get(verified.location()).await;
    assert!(profile.body.contains("Email address verified."));
    assert!(!profile.body.contains("Send verification email"));

    // One-time: the same link does nothing the second time.
    let again = browser.submit(&confirm, "/account/verify-email", &[]).await;
    assert_eq!(again.status, StatusCode::BAD_REQUEST);
    assert!(again.body.contains("no longer works"));
    assert_eq!(browser.get(&link).await.status, StatusCode::BAD_REQUEST);

    // Apps that may see the email now see it verified.
    let client = app.register_client("openid email", true).await;
    let pkce = new_pkce();
    let uri = authorize_uri(&client.client.client_id, "openid email", &pkce, &[]);
    let code = authorize_and_approve(&mut browser, &uri).await;
    let tokens = exchange_code(&app, &client, &code, &pkce.verifier)
        .await
        .json();
    let claims = app
        .get_with_bearer("/oauth/userinfo", tokens["access_token"].as_str().unwrap())
        .await
        .json();
    assert_eq!(claims["email"], "new@example.com");
    assert_eq!(claims["email_verified"], true);
}

#[sqlx::test]
async fn link_works_only_for_its_account_signed_in(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut owner = signed_in(&app, "owner@example.com").await;
    let token = csrf(&mut owner).await;
    let sent = owner
        .post_form(
            "/account/profile/email/send-verification",
            &[("csrf_token", &token)],
        )
        .await;
    assert_eq!(sent.location(), "/account/profile?notice=verification-sent");
    let email = only_email(&app);
    assert_eq!(email.to, "owner@example.com");
    assert_eq!(email.kind, "verify_email");
    let link = link_in(&email);

    // Signed out: sign in first, then come back to the link.
    let mut fresh = Browser::new(&app);
    let response = fresh.get(&link).await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert!(
        response
            .location()
            .starts_with("/signin?return_to=%2Faccount%2Fverify-email%3Ftoken%3D"),
        "{}",
        response.location()
    );
    let back = fresh.sign_in("owner@example.com", Some(&link)).await;
    assert_eq!(back.location(), link);

    // Another account cannot see or use it, and does not use it up.
    let mut other = signed_in(&app, "other@example.com").await;
    let page = other.get(&link).await;
    assert_eq!(page.status, StatusCode::FORBIDDEN);
    assert!(page.body.contains("another account"));
    assert!(!page.body.contains("owner@example.com"));
    let other_token = csrf(&mut other).await;
    let token_value = link.split("token=").nth(1).unwrap();
    let refused = other
        .post_form(
            "/account/verify-email",
            &[("csrf_token", other_token.as_str()), ("token", token_value)],
        )
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(!user_row(&app, "owner@example.com").await.1);
    assert!(!user_row(&app, "other@example.com").await.1);

    let confirm = owner.get(&link).await;
    let verified = owner.submit(&confirm, "/account/verify-email", &[]).await;
    assert_eq!(verified.status, StatusCode::SEE_OTHER);
    assert!(user_row(&app, "owner@example.com").await.1);
}

#[sqlx::test]
async fn expired_link_does_not_verify(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = signed_in(&app, "user@example.com").await;
    let token = csrf(&mut browser).await;
    browser
        .post_form(
            "/account/profile/email/send-verification",
            &[("csrf_token", &token)],
        )
        .await;
    let link = link_in(&only_email(&app));

    sqlx::query("UPDATE email_verification_tokens SET expires_at = now() - interval '1 second'")
        .execute(app.db())
        .await
        .unwrap();

    let page = browser.get(&link).await;
    assert_eq!(page.status, StatusCode::BAD_REQUEST);
    assert!(page.body.contains("expired"));
    assert!(!user_row(&app, "user@example.com").await.1);
}

#[sqlx::test]
async fn verification_emails_are_rate_limited(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = signed_in(&app, "user@example.com").await;
    let token = csrf(&mut browser).await;
    let send = [("csrf_token", token.as_str())];

    let first = browser
        .post_form("/account/profile/email/send-verification", &send)
        .await;
    assert_eq!(first.status, StatusCode::SEE_OTHER);
    assert_eq!(app.sent_emails().len(), 1);

    let second = browser
        .post_form("/account/profile/email/send-verification", &send)
        .await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        second.body.contains("less than a minute ago"),
        "{}",
        second.body
    );
    assert!(app.sent_emails().is_empty());

    // Past the cooldown, but five links to this address in the last hour.
    for _ in 0..4 {
        sqlx::query(
            "UPDATE email_verification_tokens SET created_at = created_at - interval '2 minutes'",
        )
        .execute(app.db())
        .await
        .unwrap();
        let response = browser
            .post_form("/account/profile/email/send-verification", &send)
            .await;
        assert_eq!(response.status, StatusCode::SEE_OTHER);
    }
    assert_eq!(app.sent_emails().len(), 4);
    sqlx::query(
        "UPDATE email_verification_tokens SET created_at = created_at - interval '2 minutes'",
    )
    .execute(app.db())
    .await
    .unwrap();
    let capped = browser
        .post_form("/account/profile/email/send-verification", &send)
        .await;
    assert_eq!(capped.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        capped.body.contains("Try again in an hour"),
        "{}",
        capped.body
    );
    assert!(app.sent_emails().is_empty());
}

#[sqlx::test]
async fn secondary_email_needs_the_password_and_a_new_address(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = signed_in(&app, "user@example.com").await;
    let token = csrf(&mut browser).await;

    for (email, password, message) in [
        (
            "second@example.com",
            "wrong password",
            "Your password is incorrect.",
        ),
        ("not-an-address", PASSWORD, "valid email address"),
        ("USER@example.com", PASSWORD, "already your primary email"),
    ] {
        let response = browser
            .post_form(
                "/account/profile/secondary-email",
                &[
                    ("csrf_token", &token),
                    ("email", email),
                    ("password", password),
                ],
            )
            .await;
        assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY, "{email}");
        assert!(
            response.body.contains(message),
            "{email}: {}",
            response.body
        );
        // What was typed comes back so a typo can be fixed; the password never does.
        assert!(response.body.contains(&format!(r#"value="{email}""#)));
        assert!(!response.body.contains("wrong password"));
    }
    assert_eq!(user_row(&app, "user@example.com").await.2, None);
    assert!(app.sent_emails().is_empty());
}

#[sqlx::test]
async fn secondary_email_can_be_added_verified_changed_and_removed(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = signed_in(&app, "user@example.com").await;
    let token = csrf(&mut browser).await;

    // Add: stored lower-cased and unverified, and a link is emailed to it.
    let added = browser
        .post_form(
            "/account/profile/secondary-email",
            &[
                ("csrf_token", &token),
                ("email", " First@Example.com "),
                ("password", PASSWORD),
            ],
        )
        .await;
    assert_eq!(added.status, StatusCode::SEE_OTHER);
    assert_eq!(added.location(), "/account/profile?notice=secondary-added");
    let row = user_row(&app, "user@example.com").await;
    assert_eq!(row.2.as_deref(), Some("first@example.com"));
    assert!(!row.3);
    let email = only_email(&app);
    assert_eq!(email.to, "first@example.com");
    assert_eq!(email.subject, "Verify your secondary email address");
    assert!(
        !email.text.contains("user@example.com"),
        "a mistyped secondary address must not learn the primary one"
    );
    let first_link = link_in(&email);

    // Change it before verifying: the first link stops working.
    let profile = browser.get("/account/profile").await;
    assert!(profile.body.contains("first@example.com"));
    assert!(profile.body.contains("Change address"));
    browser
        .post_form(
            "/account/profile/secondary-email",
            &[
                ("csrf_token", &token),
                ("email", "second@example.com"),
                ("password", PASSWORD),
            ],
        )
        .await;
    let second_link = link_in(&only_email(&app));
    assert_eq!(
        browser.get(&first_link).await.status,
        StatusCode::BAD_REQUEST
    );

    // Verify the new one. Only the secondary address becomes verified.
    let confirm = browser.get(&second_link).await;
    assert!(
        confirm.body.contains("the secondary email of"),
        "{}",
        confirm.body
    );
    browser.submit(&confirm, "/account/verify-email", &[]).await;
    let row = user_row(&app, "user@example.com").await;
    assert_eq!(row.2.as_deref(), Some("second@example.com"));
    assert!(row.3, "secondary verified");
    assert!(!row.1, "primary untouched");
    let account = browser.get("/account").await;
    assert!(account.body.contains("second@example.com"));

    // Remove.
    let removed = browser
        .post_form(
            "/account/profile/secondary-email/remove",
            &[("csrf_token", &token)],
        )
        .await;
    assert_eq!(
        removed.location(),
        "/account/profile?notice=secondary-removed"
    );
    let row = user_row(&app, "user@example.com").await;
    assert_eq!(row.2, None);
    assert!(!row.3);
}

#[sqlx::test]
async fn secondary_email_may_be_another_accounts_address(pool: PgPool) {
    // Refusing it would tell the person typing that the address has an account.
    let app = TestApp::new(pool);
    app.create_user("taken@example.com").await;
    let mut browser = signed_in(&app, "user@example.com").await;
    let token = csrf(&mut browser).await;

    let response = browser
        .post_form(
            "/account/profile/secondary-email",
            &[
                ("csrf_token", &token),
                ("email", "taken@example.com"),
                ("password", PASSWORD),
            ],
        )
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(
        user_row(&app, "user@example.com").await.2.as_deref(),
        Some("taken@example.com")
    );
}
