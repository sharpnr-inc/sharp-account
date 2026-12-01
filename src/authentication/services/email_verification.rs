//! Proving that a person can read an email address.
//!
//! ```text
//!  1. request()/start()   new one-time token for an address on the account;
//!                         SHA-256(token) is stored, the controller emails
//!                         /account/verify-email?token=<token>
//!  2. check_link()        GET of that link: a page with a "Verify" button,
//!                         for the signed-in owner of the link only
//!  3. confirm()           POST from the button: the link is used up and the
//!                         address is marked verified
//! ```
//!
//! Three rules shape it:
//!
//! * **The owner must be signed in.** Without that, someone could add *your*
//!   address to *their* account and wait for you to click the link out of
//!   curiosity; their account would then hold a verified address it does not
//!   own. Requiring the account's session means the person reading the
//!   mailbox and the person holding the account are the same.
//! * **Opening the link changes nothing.** Mail scanners and link previews
//!   open links in emails. Only the POST from the page verifies.
//! * **A link verifies the address it was sent to**, not whatever the
//!   account's address is when it is opened. It stops working once that
//!   address is no longer on the account.
//!
//! Sending is rate limited ([`limit_reached`]), so the profile page cannot be
//! used to flood an inbox with email from our domain.

use chrono::{DateTime, Duration, Utc};
use sea_orm::{ConnectionTrait, DatabaseConnection, TransactionTrait};
use uuid::Uuid;

use crate::{
    authentication::{
        repo::{email_verifications, users},
        services::user::User,
    },
    shared::{
        database::SecretHash,
        error::AppError,
        secret::{generate_token, hash_token},
    },
};

/// A verification link as stored. The SeaORM model for
/// `email_verification_tokens`; `token_hash` prints `<redacted>`.
pub use crate::authentication::models::email_verification_tokens::Model as VerificationToken;

/// How long a link works after it is sent.
pub const VERIFICATION_TTL: Duration = Duration::hours(24);

/// Minimum time between two links to the same address.
pub const RESEND_COOLDOWN: Duration = Duration::minutes(1);

/// Links per address per hour, whichever accounts asked for them.
pub const MAX_PER_ADDRESS_PER_HOUR: u64 = 5;

/// Links per account per hour, to any addresses. Without it one account
/// could change its secondary email again and again to reach many inboxes.
pub const MAX_PER_ACCOUNT_PER_HOUR: u64 = 10;

/// Which of the account's addresses a link is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhichEmail {
    Primary,
    Secondary,
}

/// A link that was just created, to be emailed to `address`.
///
/// Deliberately not `Debug`: `token` is the raw secret, which exists only
/// here and in the email.
pub struct NewLink {
    pub address: String,
    pub token: String,
}

/// Why no link was sent. The messages are safe to show to the user.
#[derive(Debug, thiserror::Error)]
pub enum SendLimit {
    #[error(
        "A verification email was sent to this address less than a minute ago. \
         Check your inbox, or wait a minute and try again."
    )]
    TooSoon,
    #[error("Too many verification emails were sent recently. Try again in an hour.")]
    TooMany,
}

#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error(transparent)]
    Limited(#[from] SendLimit),
    #[error(transparent)]
    Internal(#[from] AppError),
}

/// What a link can do for the signed-in user, for the page it opens.
pub enum LinkCheck {
    /// It can verify `address`.
    Ready { address: String, which: WhichEmail },
    /// It was sent for a different Sharpnr account.
    OtherAccount,
    /// Unknown, expired, used, or for an address no longer on the account.
    Unusable,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfirmError {
    /// Unknown, expired, used, another account's, or for an address no
    /// longer on the account. The POST comes from the page that
    /// [`check_link`] just allowed, so one message covers them all.
    #[error("This link has expired or was already used.")]
    Unusable,
    #[error(transparent)]
    Internal(#[from] AppError),
}

/// Creates a link for `address` without checking the rate limits.
///
/// Only for sign-up, and for callers that already called [`limit_reached`].
/// Sign-up is safe without a limit because an address can be an account's
/// primary email only once, so it cannot be repeated to flood an inbox.
pub async fn start(
    db: &impl ConnectionTrait,
    user_id: Uuid,
    address: &str,
) -> Result<NewLink, AppError> {
    let token = generate_token();
    let now = Utc::now();
    email_verifications::insert(
        db,
        &VerificationToken {
            id: Uuid::now_v7(),
            user_id,
            email: address.to_owned(),
            token_hash: SecretHash::from(hash_token(&token)),
            expires_at: now + VERIFICATION_TTL,
            created_at: now,
            used_at: None,
        },
    )
    .await?;

    tracing::info!(target: "audit", event = "email_verification_sent", %user_id);
    Ok(NewLink {
        address: address.to_owned(),
        token,
    })
}

/// Creates a link for `address`, one of `user_id`'s addresses, if the rate
/// limits allow.
pub async fn request(
    db: &DatabaseConnection,
    user_id: Uuid,
    address: &str,
) -> Result<NewLink, RequestError> {
    if let Some(limit) = limit_reached(db, user_id, address).await? {
        return Err(limit.into());
    }
    Ok(start(db, user_id, address).await?)
}

/// Whether sending `user_id` another link to `address` now would break a
/// rate limit, and which one.
pub async fn limit_reached(
    db: &impl ConnectionTrait,
    user_id: Uuid,
    address: &str,
) -> Result<Option<SendLimit>, AppError> {
    let now = Utc::now();
    let hour_ago = now - Duration::hours(1);

    let to_address = email_verifications::list_sent_to(db, address, hour_ago).await?;
    let sent_at: Vec<DateTime<Utc>> = to_address.iter().map(|link| link.created_at).collect();
    let by_account = email_verifications::count_sent_by(db, user_id, hour_ago).await?;

    Ok(check_limits(now, &sent_at, by_account))
}

/// The rate-limit rules, separate from the queries so they can be tested
/// without a database. `sent_to_address` are the send times to this address
/// in the past hour; `sent_by_account` counts this account's sends in it.
fn check_limits(
    now: DateTime<Utc>,
    sent_to_address: &[DateTime<Utc>],
    sent_by_account: u64,
) -> Option<SendLimit> {
    if sent_to_address
        .iter()
        .any(|sent| *sent > now - RESEND_COOLDOWN)
    {
        Some(SendLimit::TooSoon)
    } else if sent_to_address.len() as u64 >= MAX_PER_ADDRESS_PER_HOUR
        || sent_by_account >= MAX_PER_ACCOUNT_PER_HOUR
    {
        Some(SendLimit::TooMany)
    } else {
        None
    }
}

/// Looks at a link opened by the signed-in `user`, without using it up.
pub async fn check_link(
    db: &DatabaseConnection,
    user: &User,
    token: &str,
) -> Result<LinkCheck, AppError> {
    let Some(link) =
        email_verifications::find_usable_by_hash(db, &hash_token(token), Utc::now()).await?
    else {
        return Ok(LinkCheck::Unusable);
    };
    if link.user_id != user.id {
        return Ok(LinkCheck::OtherAccount);
    }
    Ok(match which_email(user, &link.email) {
        Some(which) => LinkCheck::Ready {
            address: link.email,
            which,
        },
        None => LinkCheck::Unusable,
    })
}

/// Uses up the link and marks its address verified on `user`'s account.
pub async fn confirm(
    db: &DatabaseConnection,
    user: &User,
    token: &str,
) -> Result<WhichEmail, ConfirmError> {
    let now = Utc::now();
    let tx = db.begin().await.map_err(AppError::from)?;

    let Some(link) = email_verifications::claim(&tx, &hash_token(token), user.id, now)
        .await
        .map_err(AppError::from)?
    else {
        return Err(ConfirmError::Unusable);
    };

    // Each update re-checks that the address is still on the account, in the
    // same statement, so a change made a moment ago cannot slip in between.
    let which = if users::mark_email_verified(&tx, user.id, &link.email, now)
        .await
        .map_err(AppError::from)?
    {
        WhichEmail::Primary
    } else if users::mark_secondary_email_verified(&tx, user.id, &link.email, now)
        .await
        .map_err(AppError::from)?
    {
        WhichEmail::Secondary
    } else {
        // The address left the account. The link stays used up: it can
        // never verify anything again.
        tx.commit().await.map_err(AppError::from)?;
        return Err(ConfirmError::Unusable);
    };

    email_verifications::use_all_for_address(&tx, user.id, &link.email, now)
        .await
        .map_err(AppError::from)?;
    tx.commit().await.map_err(AppError::from)?;

    tracing::info!(
        target: "audit",
        event = "email_verified",
        user_id = %user.id,
        which = ?which,
    );
    Ok(which)
}

/// Which of `user`'s addresses `address` is, if either.
fn which_email(user: &User, address: &str) -> Option<WhichEmail> {
    if user.email == address {
        Some(WhichEmail::Primary)
    } else if user.secondary_email.as_deref() == Some(address) {
        Some(WhichEmail::Secondary)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ago(now: DateTime<Utc>, seconds: i64) -> DateTime<Utc> {
        now - Duration::seconds(seconds)
    }

    #[test]
    fn first_link_is_allowed() {
        assert!(check_limits(Utc::now(), &[], 0).is_none());
    }

    #[test]
    fn second_link_within_a_minute_is_too_soon() {
        let now = Utc::now();
        assert!(matches!(
            check_limits(now, &[ago(now, 30)], 1),
            Some(SendLimit::TooSoon)
        ));
        assert!(check_limits(now, &[ago(now, 90)], 1).is_none());
    }

    #[test]
    fn hourly_caps_apply_per_address_and_per_account() {
        let now = Utc::now();
        let five: Vec<_> = (1..=5).map(|i| ago(now, i * 300)).collect();
        assert!(matches!(
            check_limits(now, &five, 5),
            Some(SendLimit::TooMany)
        ));
        assert!(check_limits(now, &five[..4], 4).is_none());

        // A fresh address, but this account has already sent its ten.
        assert!(matches!(
            check_limits(now, &[], MAX_PER_ACCOUNT_PER_HOUR),
            Some(SendLimit::TooMany)
        ));
    }
}
