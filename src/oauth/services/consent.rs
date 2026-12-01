//! User consent.
//!
//! Before a client receives any access, the user must approve the scopes it
//! asked for. We remember the approval in `oauth_consents` so the user is only
//! asked again when a client requests *more* than it already has.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sea_orm::DatabaseConnection;
use uuid::Uuid;

use crate::{
    oauth::{
        repo::{clients, consents, scopes},
        services::scope::ScopeSet,
    },
    shared::error::AppError,
};

/// An application the user has approved, as the account page lists it.
#[derive(Debug, Clone)]
pub struct ConnectedApp {
    /// The name its developer registered. Shown escaped, like everywhere.
    pub name: String,
    /// What the app may do, in the consent screen's words ("See your email
    /// address"), in the order of [`permission_rank`].
    pub permissions: Vec<String>,
    /// When the user first approved it.
    pub connected_at: DateTime<Utc>,
}

/// Sort key for listing an app's permissions: signing in (`openid`) first,
/// staying connected (`offline_access`) last, the rest by name between.
fn permission_rank(scope: &str) -> u8 {
    match scope {
        "openid" => 0,
        "offline_access" => 2,
        _ => 1,
    }
}

/// The scopes `user_id` has approved for `client_id` (UUID), if any.
pub async fn granted_scopes(
    db: &DatabaseConnection,
    user_id: Uuid,
    client_id: Uuid,
) -> Result<Option<ScopeSet>, AppError> {
    let scopes = consents::find_active(db, user_id, client_id).await?;
    Ok(scopes.map(|scopes| scopes.into_iter().collect()))
}

/// Records approval of `scopes`, adding to anything approved earlier.
pub async fn grant(
    db: &DatabaseConnection,
    user_id: Uuid,
    client_id: Uuid,
    scopes: &ScopeSet,
) -> Result<(), AppError> {
    let all = match granted_scopes(db, user_id, client_id).await? {
        Some(existing) => existing.union(scopes),
        None => scopes.clone(),
    };
    consents::upsert(db, user_id, client_id, &all.to_vec(), Utc::now()).await?;

    tracing::info!(
        target: "audit",
        event = "consent_granted",
        %user_id,
        client = %client_id,
        scopes = %all
    );
    Ok(())
}

/// The applications `user_id` has approved and not revoked, most recently
/// approved first.
///
/// Three small queries (consents, then their clients, then the scope
/// descriptions) instead of a join: the tables have no SeaORM relations, and a
/// user approves a handful of apps, not thousands.
pub async fn connected_apps(
    db: &DatabaseConnection,
    user_id: Uuid,
) -> Result<Vec<ConnectedApp>, AppError> {
    let consents = consents::list_active_by_user(db, user_id).await?;
    if consents.is_empty() {
        return Ok(Vec::new());
    }

    let client_ids: Vec<Uuid> = consents.iter().map(|consent| consent.client_id).collect();
    let names: HashMap<Uuid, String> = clients::find_by_ids(db, &client_ids)
        .await?
        .into_iter()
        .map(|client| (client.id, client.name))
        .collect();

    let mut scope_names: Vec<String> = consents
        .iter()
        .flat_map(|consent| consent.scopes.iter().cloned())
        .collect();
    scope_names.sort();
    scope_names.dedup();
    let descriptions: HashMap<String, String> = scopes::find_by_names(db, &scope_names)
        .await?
        .into_iter()
        .map(|scope| (scope.name, scope.description))
        .collect();

    Ok(consents
        .into_iter()
        // `ON DELETE CASCADE` removes a deleted client's consents, so a
        // missing name only happens if a client is deleted mid-request.
        .filter_map(|consent| {
            let name = names.get(&consent.client_id)?.clone();
            let mut scopes = consent.scopes;
            scopes.sort_by_key(|scope| (permission_rank(scope), scope.clone()));
            let permissions = scopes
                .into_iter()
                .map(|scope| descriptions.get(&scope).cloned().unwrap_or(scope))
                .collect();
            Some(ConnectedApp {
                name,
                permissions,
                connected_at: consent.created_at,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_start_with_sign_in_and_end_with_offline_access() {
        let mut scopes = ["profile", "offline_access", "email", "openid"].map(String::from);
        scopes.sort_by_key(|scope| (permission_rank(scope), scope.clone()));
        assert_eq!(scopes, ["openid", "email", "profile", "offline_access"]);
    }
}
