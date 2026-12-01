//! Integration tests: health, sign-up, sign-in, sessions and logout.

mod common;

use axum::http::StatusCode;
use common::{Browser, PASSWORD, TestApp, authorize_and_approve, authorize_uri, new_pkce};
use sqlx::PgPool;

#[sqlx::test]
async fn health_endpoint_responds(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/health").await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body, "sharp-account is alive");
}

#[sqlx::test]
async fn favicon_is_served_as_cacheable_svg(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/favicon.svg").await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.headers["content-type"], "image/svg+xml");
    // Must override the `no-store` default from the security middleware.
    assert_eq!(response.headers["cache-control"], "public, max-age=86400");
    assert!(response.body.starts_with("<svg"));
}

#[sqlx::test]
async fn heading_font_is_served_from_our_origin(pool: PgPool) {
    let app = TestApp::new(pool);
    let font = app.get("/fonts/archivo-latin.woff2").await;
    assert_eq!(font.status, StatusCode::OK);
    assert_eq!(font.headers["content-type"], "font/woff2");
    assert_eq!(
        font.headers["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert!(font.body.starts_with("wOF2"));
    // Only the listed files exist.
    assert_eq!(
        app.get("/fonts/missing.woff2").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.get("/fonts/..%2FCargo.toml").await.status,
        StatusCode::NOT_FOUND
    );

    // The CSP lets pages load fonts from our origin, and nowhere else.
    let page = app.get("/signin").await;
    let csp = page.headers["content-security-policy"].to_str().unwrap();
    assert!(csp.contains("font-src 'self'"), "{csp}");
    assert!(page.body.contains(r#"href="/fonts/archivo-latin.woff2""#));
}

#[sqlx::test]
async fn stylesheets_are_served_as_cacheable_css(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/css/base.css").await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.headers["content-type"], "text/css; charset=utf-8");
    assert_eq!(response.headers["cache-control"], "public, max-age=3600");
    assert!(response.body.contains("--red: #ec3013"));

    // Only the listed files exist; nothing is read from disk by name.
    assert_eq!(
        app.get("/css/missing.css").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.get("/css/..%2FCargo.toml").await.status,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn pages_link_stylesheets_without_allowing_inline_styles(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/signin").await;
    // Links carry a content hash (`?v=…`) so a deploy's new CSS is never
    // paired with the browser's cached copy of the old one.
    assert!(response.body.contains(r#"href="/css/base.css?v="#));
    assert!(response.body.contains(r#"href="/css/auth.css?v="#));
    assert!(response.body.contains(r#"href="/css/signin.css?v="#));
    let auth_css = response
        .body
        .split(r#"href=""#)
        .find_map(|rest| {
            rest.split('"')
                .next()
                .filter(|url| url.starts_with("/css/auth.css?v="))
        })
        .unwrap();
    assert_eq!(app.get(auth_css).await.status, StatusCode::OK);
    assert!(!response.body.contains("<style"));

    let csp = response.headers["content-security-policy"]
        .to_str()
        .unwrap();
    assert!(csp.contains("style-src 'self'"), "{csp}");
    assert!(!csp.contains("unsafe-inline"), "{csp}");
}

#[sqlx::test]
async fn security_headers_are_present(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/signin").await;
    assert_eq!(response.headers["x-frame-options"], "DENY");
    assert!(
        response.headers["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(response.headers["cache-control"], "no-store");
}

#[sqlx::test]
async fn root_page_is_the_sign_up_form(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/").await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(response.body.contains(r#"href="/css/auth.css?v="#));
    assert!(response.body.contains(r#"href="/css/signup.css?v="#));
    assert!(response.body.contains(r#"action="/""#));
    assert!(response.body.contains(r#"href="/signin""#));
    assert!(!response.body.contains(r#"action="/logout""#));
}

#[sqlx::test]
async fn old_sign_up_url_redirects_to_root_keeping_return_to(pool: PgPool) {
    let app = TestApp::new(pool);

    let plain = app.get("/signup").await;
    assert_eq!(plain.status, StatusCode::SEE_OTHER);
    assert_eq!(plain.location(), "/");

    let with_return = app
        .get("/signup?return_to=%2Foauth%2Fauthorize%3Fclient_id%3Dabc")
        .await;
    assert_eq!(with_return.status, StatusCode::SEE_OTHER);
    assert_eq!(
        with_return.location(),
        "/?return_to=%2Foauth%2Fauthorize%3Fclient_id%3Dabc"
    );

    // An off-site return_to is dropped here too, not passed along.
    let evil = app
        .get("/signup?return_to=https%3A%2F%2Fevil.example")
        .await;
    assert_eq!(evil.location(), "/?return_to=%2Faccount");
}

#[sqlx::test]
async fn account_page_requires_sign_in(pool: PgPool) {
    let app = TestApp::new(pool);
    let response = app.get("/account").await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(response.location(), "/signin?return_to=%2Faccount");
}

#[sqlx::test]
async fn signed_in_root_goes_to_account_unless_mid_flow(pool: PgPool) {
    let app = TestApp::new(pool);
    app.create_user("user@example.com").await;
    let mut browser = Browser::new(&app);
    browser.sign_in("user@example.com", None).await;

    let root = browser.get("/").await;
    assert_eq!(root.status, StatusCode::SEE_OTHER);
    assert_eq!(root.location(), "/account");

    // Reached from a sign-in page during an OAuth flow: show the form, so a
    // signed-in user can still create a different account.
    let mid_flow = browser.get("/?return_to=%2Foauth%2Fauthorize").await;
    assert_eq!(mid_flow.status, StatusCode::OK);
    assert!(mid_flow.body.contains(r#"action="/""#));
}

#[sqlx::test]
async fn sign_up_creates_account_and_session(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = Browser::new(&app);

    let page = browser.get("/").await;
    let response = browser
        .submit(
            &page,
            "/",
            &[
                ("email", "New@Example.com"),
                ("password", PASSWORD),
                ("display_name", "New"),
            ],
        )
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    assert_eq!(response.location(), "/account");
    assert!(browser.cookies.contains_key("sharp_session"));

    let account = browser.get("/account").await;
    assert_eq!(account.status, StatusCode::OK);
    assert!(account.body.contains(r#"href="/css/account.css?v="#));
    assert!(
        account.body.contains("new@example.com"),
        "email should be normalised: {}",
        account.body
    );

    // The password is stored as an Argon2id hash, never in plaintext.
    let hash: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE email = 'new@example.com'")
            .fetch_one(app.db())
            .await
            .unwrap();
    assert!(hash.starts_with("$argon2id$"));
    assert!(!hash.contains(PASSWORD));
}

#[sqlx::test]
async fn sign_up_queues_a_welcome_email(pool: PgPool) {
    let app = TestApp::new(pool);
    let mut browser = Browser::new(&app);

    let page = browser.get("/").await;
    let response = browser
        .submit(
            &page,
            "/",
            &[("email", "Welcome@Example.com"), ("password", PASSWORD)],
        )
        .await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);

    let emails = app.sent_emails();
    assert_eq!(emails.len(), 1, "{emails:?}");
    let email = &emails[0];
    assert_eq!(email.kind, "welcome");
    assert_eq!(
        email.to, "welcome@example.com",
        "address should be normalised"
    );
    assert_eq!(email.subject, "Welcome to Sharpnr");
    // Its button is the first link that verifies the new address.
    assert!(
        email
            .html
            .contains(r#"href="http://localhost:3000/account/verify-email?token="#),
        "{}",
        email.html
    );
    assert!(
        email
            .text
            .contains("http://localhost:3000/account/verify-email?token="),
        "{}",
        email.text
    );

    let user_id: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE email = 'welcome@example.com'")
            .fetch_one(app.db())
            .await
            .unwrap();
    assert_eq!(email.user_id, user_id);
}

#[sqlx::test]
async fn duplicate_email_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    app.create_user("taken@example.com").await;
    let mut browser = Browser::new(&app);

    let page = browser.get("/").await;
    let response = browser
        .submit(
            &page,
            "/",
            &[("email", "TAKEN@example.com"), ("password", PASSWORD)],
        )
        .await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(response.body.contains("already exists"));
    // A refused sign-up must not email the address's real owner.
    assert!(app.sent_emails().is_empty());
}

#[sqlx::test]
async fn sign_in_logout_and_session_invalidation(pool: PgPool) {
    let app = TestApp::new(pool);
    app.create_user("user@example.com").await;
    let mut browser = Browser::new(&app);

    let response = browser.sign_in("user@example.com", None).await;
    assert_eq!(response.status, StatusCode::SEE_OTHER);
    let session_cookie = browser.cookies["sharp_session"].clone();
    assert!(browser.get("/account").await.body.contains("signed in as"));

    // The raw session token is not stored in the database.
    let raw_stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_sessions WHERE session_token_hash = $1")
            .bind(&session_cookie)
            .fetch_one(app.db())
            .await
            .unwrap();
    assert_eq!(raw_stored, 0);

    let account = browser.get("/account").await;
    let logout = browser.submit(&account, "/logout", &[]).await;
    assert_eq!(logout.status, StatusCode::SEE_OTHER);
    assert_eq!(logout.location(), "/");
    assert!(!browser.cookies.contains_key("sharp_session"));

    // Re-using the old cookie after logout must not work: the session was
    // revoked server-side, not just deleted from the browser.
    browser
        .cookies
        .insert("sharp_session".into(), session_cookie);
    let after = browser.get("/account").await;
    assert_eq!(after.status, StatusCode::SEE_OTHER);
    assert_eq!(after.location(), "/signin?return_to=%2Faccount");
}

#[sqlx::test]
async fn account_dashboard_lists_connected_apps_and_sessions(pool: PgPool) {
    let app = TestApp::new(pool);
    app.create_user("user@example.com").await;
    let client = app.register_client("openid email", true).await;

    // The same user, signed in on two browsers.
    let mut laptop = Browser::new(&app);
    laptop.sign_in("user@example.com", None).await;
    let mut browser = Browser::new(&app);
    browser.sign_in("user@example.com", None).await;

    let page = browser.get("/account").await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("No connected apps yet"), "{}", page.body);
    assert!(page.body.contains(r#"href="/css/dashboard.css?v="#));

    let pkce = new_pkce();
    let uri = authorize_uri(&client.client.client_id, "openid email", &pkce, &[]);
    authorize_and_approve(&mut browser, &uri).await;

    let page = browser.get("/account").await;
    assert!(page.body.contains("Example App"), "{}", page.body);
    assert!(
        page.body.contains("See your email address"),
        "{}",
        page.body
    );
    assert!(!page.body.contains("No connected apps yet"));
    // This browser is marked; the laptop's session is listed as another one.
    assert_eq!(page.body.matches("This browser").count(), 1);
    assert_eq!(page.body.matches("Browser session").count(), 1);
    assert!(
        page.body.find("This browser") < page.body.find("Browser session"),
        "the current session is listed first"
    );
    // Sign-out is the only form, so the page carries exactly one CSRF field.
    assert_eq!(page.hidden_fields().len(), 1);
}

#[sqlx::test]
async fn wrong_password_and_unknown_email_look_identical(pool: PgPool) {
    let app = TestApp::new(pool);
    app.create_user("user@example.com").await;
    let mut browser = Browser::new(&app);

    let page = browser.get("/signin").await;
    let wrong_password = browser
        .submit(
            &page,
            "/signin",
            &[("email", "user@example.com"), ("password", "nope-nope")],
        )
        .await;
    let unknown_email = browser
        .submit(
            &page,
            "/signin",
            &[("email", "ghost@example.com"), ("password", "nope-nope")],
        )
        .await;

    assert_eq!(wrong_password.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown_email.status, StatusCode::UNAUTHORIZED);
    assert!(wrong_password.body.contains("Invalid email or password."));
    assert!(unknown_email.body.contains("Invalid email or password."));
    assert!(!browser.cookies.contains_key("sharp_session"));
}

#[sqlx::test]
async fn sign_in_without_csrf_token_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    app.create_user("user@example.com").await;
    let mut browser = Browser::new(&app);

    // Simulates a cross-site form post: no CSRF cookie / field.
    let response = browser
        .post_form(
            "/signin",
            &[("email", "user@example.com"), ("password", PASSWORD)],
        )
        .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert!(!browser.cookies.contains_key("sharp_session"));
}

#[sqlx::test]
async fn sign_in_does_not_redirect_off_site(pool: PgPool) {
    let app = TestApp::new(pool);
    app.create_user("user@example.com").await;
    let mut browser = Browser::new(&app);

    for evil in [
        "https://evil.example/phish",
        "//evil.example",
        "/\\evil.example",
    ] {
        let response = browser.sign_in("user@example.com", Some(evil)).await;
        assert_eq!(
            response.location(),
            "/account",
            "return_to {evil:?} must be ignored"
        );
    }
}
