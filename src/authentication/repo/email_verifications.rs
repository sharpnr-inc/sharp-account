//! Queries for the `email_verification_tokens` table.
//!
//! Links are always looked up by `token_hash`; the raw token never reaches
//! the database.

use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter,
    UpdateMany, sea_query::Expr,
};
use uuid::Uuid;

use crate::authentication::{
    models::email_verification_tokens::{Column, Entity as Tokens},
    services::email_verification::VerificationToken,
};

pub async fn insert(db: &impl ConnectionTrait, token: &VerificationToken) -> Result<(), DbErr> {
    Tokens::insert(token.clone().into_active_model())
        .exec(db)
        .await?;
    Ok(())
}

/// A link that is neither used nor expired, whoever it belongs to.
pub async fn find_usable_by_hash(
    db: &impl ConnectionTrait,
    token_hash: &str,
    now: DateTime<Utc>,
) -> Result<Option<VerificationToken>, DbErr> {
    Tokens::find()
        .filter(Column::TokenHash.eq(token_hash))
        .filter(Column::UsedAt.is_null())
        .filter(Column::ExpiresAt.gt(now))
        .one(db)
        .await
}

/// Builds the one statement that makes links one-time.
///
/// ```sql
/// UPDATE email_verification_tokens SET used_at = $3
/// WHERE token_hash = $1 AND user_id = $2 AND used_at IS NULL AND expires_at > $3
/// ```
///
/// Separate from [`claim`] so the test below can assert on the SQL: each
/// condition is a security property. Without `used_at IS NULL` a link works
/// twice; without `user_id` it works for whoever is signed in.
fn claim_statement(token_hash: &str, user_id: Uuid, now: DateTime<Utc>) -> UpdateMany<Tokens> {
    Tokens::update_many()
        .col_expr(Column::UsedAt, Expr::value(now))
        .filter(Column::TokenHash.eq(token_hash))
        .filter(Column::UserId.eq(user_id))
        .filter(Column::UsedAt.is_null())
        .filter(Column::ExpiresAt.gt(now))
}

/// Atomically marks `user_id`'s usable link as used and returns it
/// (`RETURNING *`). If two requests race with the same link, only one gets
/// a row back.
pub async fn claim(
    db: &impl ConnectionTrait,
    token_hash: &str,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<VerificationToken>, DbErr> {
    let claimed = claim_statement(token_hash, user_id, now)
        .exec_with_returning(db)
        .await?;
    Ok(claimed.into_iter().next())
}

/// Marks every unused link for `email` on this account as used, once the
/// address is verified: the older emails' links have nothing left to do.
pub async fn use_all_for_address(
    db: &impl ConnectionTrait,
    user_id: Uuid,
    email: &str,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    Tokens::update_many()
        .col_expr(Column::UsedAt, Expr::value(now))
        .filter(Column::UserId.eq(user_id))
        .filter(Column::Email.eq(email))
        .filter(Column::UsedAt.is_null())
        .exec(db)
        .await?;
    Ok(())
}

/// Links sent to `email` since `since`, by any account.
pub async fn list_sent_to(
    db: &impl ConnectionTrait,
    email: &str,
    since: DateTime<Utc>,
) -> Result<Vec<VerificationToken>, DbErr> {
    Tokens::find()
        .filter(Column::Email.eq(email))
        .filter(Column::CreatedAt.gt(since))
        .all(db)
        .await
}

/// How many links `user_id` has had sent since `since`, to any address.
pub async fn count_sent_by(
    db: &impl ConnectionTrait,
    user_id: Uuid,
    since: DateTime<Utc>,
) -> Result<u64, DbErr> {
    Tokens::find()
        .filter(Column::UserId.eq(user_id))
        .filter(Column::CreatedAt.gt(since))
        .count(db)
        .await
}

#[cfg(test)]
mod tests {
    use sea_orm::{DbBackend, QueryTrait};

    use super::*;

    #[test]
    fn claim_only_matches_an_unused_unexpired_link_of_this_user() {
        let sql = claim_statement("the-hash", Uuid::nil(), Utc::now())
            .build(DbBackend::Postgres)
            .to_string();

        assert!(
            sql.starts_with(r#"UPDATE "email_verification_tokens" SET "used_at" ="#),
            "{sql}"
        );
        assert!(sql.contains(r#""token_hash" = 'the-hash'"#), "{sql}");
        assert!(
            sql.contains(r#""user_id" = '00000000-0000-0000-0000-000000000000'"#),
            "{sql}"
        );
        assert!(
            sql.contains(r#""used_at" IS NULL"#),
            "one-time use depends on this: {sql}"
        );
        assert!(sql.contains(r#""expires_at" >"#), "{sql}");
    }
}
