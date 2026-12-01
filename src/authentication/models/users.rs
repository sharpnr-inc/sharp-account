//! The `users` table. Aliased as [`crate::authentication::services::user::User`].

use sea_orm::entity::prelude::*;

use crate::shared::database::SecretHash;

/// A Sharpnr account.
///
/// `password_hash` is a [`SecretHash`], so `{:?}` prints `<redacted>`.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "users")]
pub struct Model {
    /// Stable identifier. Exposed to clients as the OIDC `sub` claim.
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    /// Lower-cased email address.
    #[sea_orm(unique)]
    pub email: String,
    /// Argon2id PHC string. Never sent anywhere.
    #[sea_orm(column_type = "Text")]
    pub password_hash: SecretHash,
    pub display_name: Option<String>,
    /// Whether the user opened a verification link sent to `email`
    /// ([`crate::authentication::services::email_verification`]). Reported
    /// to clients as the OIDC `email_verified` claim.
    pub email_verified: bool,
    /// A second, lower-cased address, set on the profile page. Private to
    /// the account: never a claim, never used to sign in.
    pub secondary_email: Option<String>,
    /// Whether the user opened a verification link sent to `secondary_email`.
    /// Reset to `false` whenever that address changes.
    pub secondary_email_verified: bool,
    #[sea_orm(column_type = "TimestampWithTimeZone")]
    pub created_at: DateTimeUtc,
    #[sea_orm(column_type = "TimestampWithTimeZone")]
    pub updated_at: DateTimeUtc,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
