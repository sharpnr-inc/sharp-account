//! The `email_verification_tokens` table. Aliased as
//! [`crate::authentication::services::email_verification::VerificationToken`].

use sea_orm::entity::prelude::*;

use crate::shared::database::SecretHash;

/// A one-time link that verifies `email` for the account `user_id`.
///
/// `token_hash` is a [`SecretHash`], so `{:?}` prints `<redacted>`.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "email_verification_tokens")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub user_id: Uuid,
    /// The lower-cased address the link was sent to.
    pub email: String,
    /// `SHA-256(token)`. The raw token exists only in the emailed link.
    #[sea_orm(unique, column_type = "Text")]
    pub token_hash: SecretHash,
    #[sea_orm(column_type = "TimestampWithTimeZone")]
    pub expires_at: DateTimeUtc,
    #[sea_orm(column_type = "TimestampWithTimeZone")]
    pub created_at: DateTimeUtc,
    #[sea_orm(column_type = "TimestampWithTimeZone", nullable)]
    pub used_at: Option<DateTimeUtc>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
