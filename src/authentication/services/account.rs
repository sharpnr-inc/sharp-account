//! The account dashboard (`GET /account`): what it shows, gathered from the
//! features that own each piece.
//!
//! | Piece            | Owner                                     |
//! |------------------|-------------------------------------------|
//! | Active sessions  | [`super::session`] (`user_sessions`)       |
//! | Connected apps   | [`crate::oauth::services::consent`]        |
//! | Developer apps   | [`crate::developer::services::apps`]       |

use sea_orm::DatabaseConnection;

use crate::{
    authentication::services::{
        session::{self, Session},
        user::User,
    },
    developer::services::apps,
    oauth::services::{
        client::OAuthClient,
        consent::{self, ConnectedApp},
    },
    shared::error::AppError,
};

/// Everything on the dashboard besides the user and the current session.
pub struct AccountOverview {
    /// Signed-in browsers: the current one first, then the rest newest first.
    pub sessions: Vec<Session>,
    /// Apps the user approved through "Sign in with Sharpnr".
    pub connected_apps: Vec<ConnectedApp>,
    /// Apps the user registered in the developer portal, newest first.
    pub developer_apps: Vec<OAuthClient>,
}

/// Gathers the dashboard for `user`, who is signed in with `current`.
pub async fn overview(
    db: &DatabaseConnection,
    user: &User,
    current: &Session,
) -> Result<AccountOverview, AppError> {
    let mut sessions = session::list_active(db, user.id).await?;
    // Stable sort: the others keep their newest-first order.
    sessions.sort_by_key(|session| session.id != current.id);

    Ok(AccountOverview {
        sessions,
        connected_apps: consent::connected_apps(db, user.id).await?,
        developer_apps: apps::list(db, user).await?,
    })
}
