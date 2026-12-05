//! The one transaction shape every chat query uses: sign the request user into the database's
//! RLS session, run the caller's statements, and commit or roll back together.
//!
//! The service connects as the table owner, and the chat tables are FORCE ROW LEVEL SECURITY,
//! so the policies apply to it. `set_current_user` is what puts the caller's id (and admin bit)
//! where the policies read it.

use deadpool_postgres::Client;

use crate::error::ChatError;

/// Run `statements` in a transaction with `organizator.current_user` set to `username`.
///
/// The closure receives the numeric user id `set_current_user` resolved, so a statement never
/// has to look the caller up a second time. Any error — the session setup, the caller's own
/// statements, the commit — rolls the transaction back before it is returned.
pub async fn in_session<T, F, Fut>(client: &Client, username: &str, statements: F) -> Result<T, ChatError>
where
    F: FnOnce(i32) -> Fut,
    Fut: std::future::Future<Output = Result<T, ChatError>>,
{
    client
        .batch_execute("BEGIN")
        .await
        .map_err(ChatError::from)?;

    let user_id = match client
        .query_one(include_str!("sql/set_current_user.sql"), &[&username])
        .await
    {
        Ok(row) => row.get::<_, i32>(0),
        Err(error) => {
            let _ = client.batch_execute("ROLLBACK").await;
            return Err(ChatError::from(error));
        }
    };

    match statements(user_id).await {
        Ok(value) => {
            client
                .batch_execute("COMMIT")
                .await
                .map_err(ChatError::from)?;
            Ok(value)
        }
        Err(error) => {
            let _ = client.batch_execute("ROLLBACK").await;
            Err(error)
        }
    }
}
