//! Queries for the `users` table.

use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, IntoActiveModel, QueryFilter, UpdateMany,
    sea_query::Expr,
};
use uuid::Uuid;

use crate::authentication::{
    models::users::{Column, Entity as Users},
    services::user::User,
};

/// Fails with a unique-violation error if the email is already taken; see
/// [`crate::authentication::services::user::sign_up`], which relies on that.
pub async fn insert(db: &impl ConnectionTrait, user: &User) -> Result<(), DbErr> {
    Users::insert(user.clone().into_active_model())
        .exec(db)
        .await?;
    Ok(())
}

/// `email` must already be normalised (see [`crate::authentication::services::user::normalize_email`]).
pub async fn find_by_email(db: &impl ConnectionTrait, email: &str) -> Result<Option<User>, DbErr> {
    Users::find().filter(Column::Email.eq(email)).one(db).await
}

pub async fn find_by_id(db: &impl ConnectionTrait, id: Uuid) -> Result<Option<User>, DbErr> {
    Users::find_by_id(id).one(db).await
}

/// Sets the display name, or removes it with `None`.
pub async fn update_display_name(
    db: &impl ConnectionTrait,
    id: Uuid,
    display_name: Option<String>,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    Users::update_many()
        .col_expr(Column::DisplayName, Expr::value(display_name))
        .col_expr(Column::UpdatedAt, Expr::value(now))
        .filter(Column::Id.eq(id))
        .exec(db)
        .await?;
    Ok(())
}

/// Replaces the secondary email with an unverified `email`, or removes it
/// with `None`. Either way the old address's verification is gone.
pub async fn set_secondary_email(
    db: &impl ConnectionTrait,
    id: Uuid,
    email: Option<String>,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    Users::update_many()
        .col_expr(Column::SecondaryEmail, Expr::value(email))
        .col_expr(Column::SecondaryEmailVerified, Expr::value(false))
        .col_expr(Column::UpdatedAt, Expr::value(now))
        .filter(Column::Id.eq(id))
        .exec(db)
        .await?;
    Ok(())
}

/// ```sql
/// UPDATE users SET email_verified = TRUE, updated_at = $3
/// WHERE id = $1 AND email = $2
/// ```
///
/// The `email = $2` condition is the security property: a link verifies the
/// address it was *sent to*, so it must not verify whatever the account's
/// address happens to be by the time it is opened.
fn mark_email_verified_statement(id: Uuid, email: &str, now: DateTime<Utc>) -> UpdateMany<Users> {
    Users::update_many()
        .col_expr(Column::EmailVerified, Expr::value(true))
        .col_expr(Column::UpdatedAt, Expr::value(now))
        .filter(Column::Id.eq(id))
        .filter(Column::Email.eq(email))
}

/// Marks the primary address verified if it is still `email`. Returns
/// whether it was.
pub async fn mark_email_verified(
    db: &impl ConnectionTrait,
    id: Uuid,
    email: &str,
    now: DateTime<Utc>,
) -> Result<bool, DbErr> {
    let result = mark_email_verified_statement(id, email, now)
        .exec(db)
        .await?;
    Ok(result.rows_affected == 1)
}

/// Same as [`mark_email_verified`] for the secondary address:
/// `... SET secondary_email_verified = TRUE ... AND secondary_email = $2`.
pub async fn mark_secondary_email_verified(
    db: &impl ConnectionTrait,
    id: Uuid,
    email: &str,
    now: DateTime<Utc>,
) -> Result<bool, DbErr> {
    let result = Users::update_many()
        .col_expr(Column::SecondaryEmailVerified, Expr::value(true))
        .col_expr(Column::UpdatedAt, Expr::value(now))
        .filter(Column::Id.eq(id))
        .filter(Column::SecondaryEmail.eq(email))
        .exec(db)
        .await?;
    Ok(result.rows_affected == 1)
}

#[cfg(test)]
mod tests {
    use sea_orm::{DbBackend, QueryTrait};

    use super::*;

    #[test]
    fn verifying_matches_the_address_the_link_was_sent_to() {
        let sql = mark_email_verified_statement(Uuid::nil(), "a@example.com", Utc::now())
            .build(DbBackend::Postgres)
            .to_string();

        assert!(
            sql.starts_with(r#"UPDATE "users" SET "email_verified" = TRUE"#),
            "{sql}"
        );
        assert!(sql.contains(r#""email" = 'a@example.com'"#), "{sql}");
    }
}
