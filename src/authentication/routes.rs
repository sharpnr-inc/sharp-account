//! Routes for the authentication feature.
//!
//! | Method   | Path       | Handler                     |
//! |----------|------------|-----------------------------|
//! | GET/POST | `/`        | [`pages::sign_up_page`] / [`pages::sign_up`] |
//! | GET      | `/signup`  | [`pages::old_sign_up_url`] (redirects to `/`) |
//! | GET/POST | `/signin`  | [`pages::sign_in_page`] / [`pages::sign_in`] |
//! | GET      | `/account` | [`pages::account`]          |
//! | POST     | `/logout`  | [`pages::logout`]           |

use axum::{
    Router,
    routing::{get, post},
};

use crate::{AppState, authentication::controllers::pages};

/// Pages used by a person in a browser, on Sharpnr's own origin.
pub fn web_routes() -> Router<AppState> {
    Router::new()
        .route("/", get(pages::sign_up_page).post(pages::sign_up))
        .route("/signup", get(pages::old_sign_up_url))
        .route("/signin", get(pages::sign_in_page).post(pages::sign_in))
        .route("/account", get(pages::account))
        .route("/logout", post(pages::logout))
}
