//! Routes for the authentication feature.
//!
//! | Method   | Path                                                 | Handler |
//! |----------|------------------------------------------------------|---------|
//! | GET/POST | `/`                                                  | [`pages::sign_up_page`] / [`pages::sign_up`] |
//! | GET      | `/signup`                                            | [`pages::old_sign_up_url`] (redirects to `/`) |
//! | GET/POST | `/signin`                                            | [`pages::sign_in_page`] / [`pages::sign_in`] |
//! | GET      | `/account`                                           | [`pages::account`] |
//! | POST     | `/logout`                                            | [`pages::logout`] |
//! | GET      | `/account/profile`                                   | [`profile::show`] |
//! | POST     | `/account/profile/name`                              | [`profile::update_name`] |
//! | POST     | `/account/profile/email/send-verification`           | [`profile::send_email_verification`] |
//! | POST     | `/account/profile/secondary-email`                   | [`profile::set_secondary_email`] |
//! | POST     | `/account/profile/secondary-email/send-verification` | [`profile::send_secondary_email_verification`] |
//! | POST     | `/account/profile/secondary-email/remove`            | [`profile::remove_secondary_email`] |
//! | GET/POST | `/account/verify-email`                              | [`email_verification::verify_email_page`] / [`email_verification::verify_email`] |

use axum::{
    Router,
    routing::{get, post},
};

use crate::{
    AppState,
    authentication::controllers::{email_verification, pages, profile},
};

/// Pages used by a person in a browser, on Sharpnr's own origin.
pub fn web_routes() -> Router<AppState> {
    Router::new()
        .route("/", get(pages::sign_up_page).post(pages::sign_up))
        .route("/signup", get(pages::old_sign_up_url))
        .route("/signin", get(pages::sign_in_page).post(pages::sign_in))
        .route("/account", get(pages::account))
        .route("/logout", post(pages::logout))
        .route("/account/profile", get(profile::show))
        .route("/account/profile/name", post(profile::update_name))
        .route(
            "/account/profile/email/send-verification",
            post(profile::send_email_verification),
        )
        .route(
            "/account/profile/secondary-email",
            post(profile::set_secondary_email),
        )
        .route(
            "/account/profile/secondary-email/send-verification",
            post(profile::send_secondary_email_verification),
        )
        .route(
            "/account/profile/secondary-email/remove",
            post(profile::remove_secondary_email),
        )
        .route(
            "/account/verify-email",
            get(email_verification::verify_email_page).post(email_verification::verify_email),
        )
}
