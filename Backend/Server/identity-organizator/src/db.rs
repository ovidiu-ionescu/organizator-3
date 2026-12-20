use deadpool_postgres::{Client, Object};
use lib_axum_organizator::typedef::{GenericError, SQLstr};
use serde::Serialize;
use tokio_postgres::{Row, types::ToSql};
use tracing::debug;
use utoipa::ToSchema;

#[derive(Serialize, Debug)]
pub struct Login {
    pub id: i32,
    pub username: Option<String>,
    pub password_hash: Option<String>,
}

impl From<Row> for Login {
    fn from(row: Row) -> Self {
        Login {
            id: row.get("id"),
            username: row.get("username"),
            password_hash: row.get("password_hash"),
        }
    }
}

/// The account fields the recovery flows need beyond the password hash.
#[derive(Debug)]
pub struct UserAccount {
    pub id: i32,
    pub email: Option<String>,
    pub email_verified: bool,
}

impl From<Row> for UserAccount {
    fn from(row: Row) -> Self {
        UserAccount {
            id: row.get("id"),
            email: row.get("email"),
            email_verified: row.get("email_verified"),
        }
    }
}

pub async fn fetch_user_account(
    client: &Client,
    username: &str,
) -> Result<Option<UserAccount>, tokio_postgres::Error> {
    let stmt = client
        .prepare_cached(include_str!("sql/get_user_account.sql"))
        .await?;
    Ok(client
        .query_opt(&stmt, &[&username])
        .await?
        .map(UserAccount::from))
}

/// Find the account a forgot-password request names, by username or by email address. Username
/// is tried first if the same string could be both; the address comparison is case-insensitive.
pub async fn find_user_for_reset(
    client: &Client,
    identifier: &str,
) -> Result<Option<UserAccount>, tokio_postgres::Error> {
    let lowered = identifier.to_lowercase();
    let stmt = client
        .prepare_cached(include_str!("sql/find_user_for_reset.sql"))
        .await?;
    Ok(client
        .query_opt(&stmt, &[&identifier, &lowered])
        .await?
        .map(UserAccount::from))
}

pub enum TokenIssued {
    Issued,
    /// A token of this purpose was created less than the cooldown ago; nothing was changed or
    /// sent, and the existing token remains valid.
    Cooldown,
}

/// Advisory-lock namespace for token issuance, so simultaneous requests for one account are
/// serialized while requests for different accounts do not wait on each other.
const TOKEN_ISSUE_LOCK_NAMESPACE: i32 = 0x5057_5253;

/// Replace the account's token of one purpose with a freshly generated one, unless one was
/// issued within the cooldown. Returns whether a new token was stored; the caller sends the
/// email only in that case.
pub async fn issue_account_token(
    client: &mut Object,
    user_id: i32,
    purpose: &str,
    email: Option<&str>,
    token_hash: &[u8],
    ttl_seconds: i64,
    cooldown_seconds: i64,
) -> Result<TokenIssued, tokio_postgres::Error> {
    let tx = client.transaction().await?;
    tx.query_one(
        "SELECT pg_advisory_xact_lock($1::integer, $2::integer)",
        &[&TOKEN_ISSUE_LOCK_NAMESPACE, &user_id],
    )
    .await?;

    let recent: bool = tx
        .query_one(
            include_str!("sql/recent_token.sql"),
            &[&user_id, &purpose, &cooldown_seconds],
        )
        .await?
        .get("recent");
    if recent {
        tx.rollback().await?;
        return Ok(TokenIssued::Cooldown);
    }

    tx.execute(include_str!("sql/delete_expired_tokens.sql"), &[])
        .await?;
    tx.execute(
        include_str!("sql/delete_user_tokens_purpose.sql"),
        &[&user_id, &purpose],
    )
    .await?;
    tx.execute(
        include_str!("sql/insert_account_token.sql"),
        &[&token_hash, &user_id, &purpose, &email, &ttl_seconds],
    )
    .await?;
    tx.commit().await?;
    Ok(TokenIssued::Issued)
}

pub async fn fetch_login(client: &Client, username: &str) -> Result<Login, GenericError> {
    let stmt = client.prepare_cached(include_str!("sql/login.sql")).await?;
    let row = client.query_one(&stmt, &[&username]).await?;
    Ok(Login::from(row))
}

pub async fn get_json_query(
    db_client: &Client,
    SQLstr(query): SQLstr<'_>,
    params: &[&(dyn ToSql + Sync)],
) -> Result<String, tokio_postgres::Error> {
    let stmt = db_client.prepare_cached(query).await?;
    let row = db_client.query_one(&stmt, params).await?;
    debug!("Row is 「{:?}」", row);
    Ok(row.get(0))
}

/// A role as the API hands it out. The name is what the JWT carries; the description is what tells a
/// user which systems the role opens, and is empty rather than missing for a role that has none.
#[derive(Serialize, Debug, ToSchema)]
pub struct Role {
    pub id: i64,
    pub name: String,
    pub description: String,
}

impl From<Row> for Role {
    fn from(row: Row) -> Self {
        Role {
            id: row.get("id"),
            name: row.get("name"),
            description: row.get("description"),
        }
    }
}

pub async fn get_roles_for_user(
    db_client: &Client,
    username: &str,
) -> Result<Vec<Role>, tokio_postgres::Error> {
    let stmt = db_client
        .prepare_cached(include_str!("sql/get_roles_for_user.sql"))
        .await?;
    let rows = db_client.query(&stmt, &[&username]).await?;
    let roles: Vec<Role> = rows.into_iter().map(Role::from).collect();
    debug!("Roles for user {}: {:?}", username, roles);
    Ok(roles)
}
