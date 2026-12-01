//! The profile page's changes: the display name and the secondary email.
//!
//! Verifying an address is [`super::email_verification`]'s job; this module
//! only decides what may be stored.

use chrono::Utc;
use sea_orm::DatabaseConnection;

use crate::{
    authentication::{
        repo::users,
        services::{
            email_verification::{self, NewLink, SendLimit},
            password,
            user::{DisplayNameTooLong, User, normalize_display_name, normalize_email},
        },
    },
    shared::error::AppError,
};

/// Why a change was refused. The messages are safe to show to the user.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error(transparent)]
    InvalidDisplayName(#[from] DisplayNameTooLong),
    #[error("Please enter a valid email address.")]
    InvalidEmail,
    #[error("That is already your primary email. Enter a different address.")]
    SameAsPrimary,
    #[error("That is already your secondary email.")]
    Unchanged,
    #[error("Your password is incorrect.")]
    WrongPassword,
    /// The address would be saved but its verification email not sent.
    #[error(transparent)]
    Limited(#[from] SendLimit),
    #[error(transparent)]
    Internal(#[from] AppError),
}

/// Sets the display name, or removes it when `raw` is blank.
pub async fn update_display_name(
    db: &DatabaseConnection,
    user: &User,
    raw: &str,
) -> Result<(), ProfileError> {
    let display_name = normalize_display_name(raw)?;
    users::update_display_name(db, user.id, display_name, Utc::now())
        .await
        .map_err(AppError::from)?;
    tracing::info!(target: "audit", event = "display_name_changed", user_id = %user.id);
    Ok(())
}

/// Adds or replaces the secondary email and creates the link that verifies
/// it, for the caller to email.
///
/// Asks for the account password: a secondary address is a second way to
/// reach the account owner, so someone who only has a signed-in browser
/// (a shared computer, a stolen cookie) must not be able to set their own.
///
/// The address may belong to another account (as its primary or secondary
/// email). Refusing it would reveal that the address has an account.
pub async fn set_secondary_email(
    db: &DatabaseConnection,
    user: &User,
    raw_email: &str,
    current_password: String,
) -> Result<NewLink, ProfileError> {
    let email = normalize_email(raw_email).ok_or(ProfileError::InvalidEmail)?;
    if email == user.email {
        return Err(ProfileError::SameAsPrimary);
    }
    if user.secondary_email.as_deref() == Some(email.as_str()) {
        return Err(ProfileError::Unchanged);
    }

    let password_ok =
        password::verify_password(current_password, user.password_hash.as_str().to_owned())
            .await
            .map_err(AppError::from)?;
    if !password_ok {
        tracing::info!(target: "audit", event = "secondary_email_password_failed", user_id = %user.id);
        return Err(ProfileError::WrongPassword);
    }

    // Refuse before changing anything, so a limit never leaves a new,
    // unverifiable address on the account.
    if let Some(limit) = email_verification::limit_reached(db, user.id, &email).await? {
        return Err(limit.into());
    }

    users::set_secondary_email(db, user.id, Some(email.clone()), Utc::now())
        .await
        .map_err(AppError::from)?;
    tracing::info!(target: "audit", event = "secondary_email_set", user_id = %user.id);

    Ok(email_verification::start(db, user.id, &email).await?)
}

/// Removes the secondary email. Links already sent to it stop working,
/// because a link only verifies an address that is still on the account.
pub async fn remove_secondary_email(db: &DatabaseConnection, user: &User) -> Result<(), AppError> {
    users::set_secondary_email(db, user.id, None, Utc::now()).await?;
    tracing::info!(target: "audit", event = "secondary_email_removed", user_id = %user.id);
    Ok(())
}
