//! The database side of the chat: message history and every write that changes it.
//!
//! Everything here runs through `db::in_session`, so the RLS policies see the caller's id. The
//! service never decides who may read a message: the query is the policy's to filter.

use deadpool_postgres::Client;
use serde::{Deserialize, Serialize};
use tokio_postgres::Row;
use uuid::Uuid;

use crate::db::in_session;
use crate::error::ChatError;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UserRef {
    pub id: i32,
    pub name: String,
}

/// Somebody the reader can address, and whether the reader keeps them in the shorter list.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub id: i32,
    pub name: String,
    pub favourite: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recipient {
    pub id: i32,
    pub name: String,
    pub read_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub emoji: String,
    pub users: Vec<UserRef>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplyRef {
    pub id: i32,
    pub sender: String,
    pub body: String,
    pub deleted: bool,
    /// The parent's files, so a reply to an image-only message can show what it answers.
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: i32,
    pub sender: UserRef,
    pub body: String,
    pub created_at: i64,
    pub edited_at: Option<i64>,
    pub deleted: bool,
    pub reply_to_id: Option<i32>,
    pub reply_to: Option<ReplyRef>,
    pub recipients: Vec<Recipient>,
    pub reactions: Vec<Reaction>,
    pub attachments: Vec<Attachment>,
}

impl ChatMessage {
    /// The message as one participant may see it.
    ///
    /// The sender already sees every recipient and the replied-to message, because the database
    /// let them. A recipient's own query only returns their own receipt row and only a parent
    /// they may read, so pushing the sender's view to everybody would hand out more than a
    /// direct read would. Their copy keeps their own receipt and drops the parent text; the id
    /// still tells the page what is being replied to.
    pub fn for_viewer(&self, viewer: &str) -> Self {
        if self.sender.name == viewer {
            return self.clone();
        }
        let mut view = self.clone();
        view.recipients.retain(|recipient| recipient.name == viewer);
        view.reply_to = None;
        view
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EmailTarget {
    pub username: String,
    pub email: String,
    pub frequency: String,
}

/// One browser subscription that a notification should be pushed to.
#[derive(Clone, Debug)]
pub struct PushTarget {
    pub username: String,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPreferences {
    pub method: String,
    pub frequency: String,
    pub email: Option<String>,
    /// End of the mute in epoch milliseconds, or `None` when notifications are not muted.
    pub muted_until: Option<i64>,
}

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            method: "web".to_string(),
            frequency: "instant".to_string(),
            email: None,
            muted_until: None,
        }
    }
}

/// A message plus everyone its real-time update has to reach.
#[derive(Clone, Debug)]
pub struct UpdatedMessage {
    pub message: ChatMessage,
    pub participants: Vec<String>,
}

/// A new message, its participants, and the recipients that asked for an email or push copy.
#[derive(Clone, Debug)]
pub struct CreatedMessage {
    pub message: ChatMessage,
    pub participants: Vec<String>,
    pub emails: Vec<EmailTarget>,
    pub push: Vec<PushTarget>,
}

#[derive(Default, Debug)]
pub struct MessageFilters {
    pub sender: Option<String>,
    pub recipient: Option<String>,
    pub with: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub q: Option<String>,
    pub before_id: Option<i32>,
    pub limit: i64,
}

#[derive(Debug)]
pub struct AttachmentInput {
    pub id: Uuid,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub extension: String,
}

#[derive(Debug)]
pub struct MediaRecord {
    pub filename: String,
    pub mime_type: String,
    pub extension: String,
    pub size_bytes: i64,
}

/// The numeric id of a username, or `None` when there is no such user. `users` is readable by
/// every signed-in user, so this needs no session of its own.
async fn resolve_username(client: &Client, username: &str) -> Result<Option<i32>, ChatError> {
    let row = client
        .query_opt("SELECT id FROM users WHERE username = $1", &[&username])
        .await?;
    Ok(row.map(|row| row.get(0)))
}

async fn resolve_filter(
    client: &Client,
    username: Option<&str>,
    what: &str,
) -> Result<Option<i32>, ChatError> {
    let Some(username) = username else {
        return Ok(None);
    };
    match resolve_username(client, username).await? {
        Some(id) => Ok(Some(id)),
        None => Err(ChatError::bad_request(format!(
            "there is no user called {username} to filter by {what}"
        ))),
    }
}

/// Resolve recipient usernames to users who hold the chat role.
async fn chat_recipients(
    client: &Client,
    names: &[String],
) -> Result<Vec<(i32, String)>, ChatError> {
    let rows = client
        .query(
            "SELECT users.id, users.username
               FROM users
               JOIN user_roles ON user_roles.user_id = users.id
               JOIN roles ON roles.id = user_roles.role_id
              WHERE roles.name = 'chat'
                AND users.username = ANY($1::text[])
              ORDER BY users.username",
            &[&names.to_vec()],
        )
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect())
}

async fn fetch_message_text(client: &Client, id: i32) -> Result<String, ChatError> {
    let row = client
        .query_opt(include_str!("sql/message_by_id.sql"), &[&id])
        .await?;
    row.map(|row| row.get(0))
        .ok_or_else(|| ChatError::not_found(format!("message {id} not found")))
}

async fn fetch_participants(client: &Client, id: i32) -> Result<Vec<String>, ChatError> {
    let rows = client
        .query(include_str!("sql/participants.sql"), &[&id])
        .await?;
    Ok(rows.into_iter().map(|row| row.get(0)).collect())
}

async fn fetch_email_targets(client: &Client, id: i32) -> Result<Vec<EmailTarget>, ChatError> {
    let rows = client
        .query(include_str!("sql/email_targets.sql"), &[&id])
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| EmailTarget {
            username: row.get(0),
            email: row.get(1),
            frequency: row.get(2),
        })
        .collect())
}

async fn fetch_push_targets(client: &Client, id: i32) -> Result<Vec<PushTarget>, ChatError> {
    let rows = client
        .query(include_str!("sql/push_targets.sql"), &[&id])
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| PushTarget {
            username: row.get(0),
            endpoint: row.get(1),
            p256dh: row.get(2),
            auth: row.get(3),
        })
        .collect())
}

async fn updated(client: &Client, id: i32) -> Result<UpdatedMessage, ChatError> {
    let text = fetch_message_text(client, id).await?;
    let participants = fetch_participants(client, id).await?;
    Ok(UpdatedMessage {
        message: serde_json::from_str(&text)?,
        participants,
    })
}

pub async fn history(
    client: &Client,
    requester: &str,
    filters: &MessageFilters,
) -> Result<Vec<ChatMessage>, ChatError> {
    let sender = resolve_filter(client, filters.sender.as_deref(), "sender").await?;
    let recipient = resolve_filter(client, filters.recipient.as_deref(), "recipient").await?;
    let with = resolve_filter(client, filters.with.as_deref(), "participant").await?;
    let limit = filters.limit.clamp(1, 200);

    let texts = in_session(client, requester, move |_| async move {
        let rows = client
            .query(
                include_str!("sql/messages.sql"),
                &[
                    &sender,
                    &recipient,
                    &filters.before_id,
                    &filters.from,
                    &filters.to,
                    &filters.q,
                    &with,
                    &limit,
                ],
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| row.get::<_, String>(0))
            .collect::<Vec<_>>())
    })
    .await?;

    texts
        .into_iter()
        .map(|text| serde_json::from_str(&text).map_err(ChatError::from))
        .collect()
}

/// One message, if the caller may read it. This is what makes a reply quote clickable when the
/// original is older than the page that is open: the page asks for that one id instead of
/// walking the whole history.
pub async fn message(client: &Client, requester: &str, id: i32) -> Result<ChatMessage, ChatError> {
    in_session(client, requester, move |_| async move {
        let text = fetch_message_text(client, id).await?;
        serde_json::from_str(&text).map_err(ChatError::from)
    })
    .await
}

pub async fn contacts(client: &Client, requester: &str) -> Result<Vec<Contact>, ChatError> {
    in_session(client, requester, |requester_id| async move {
        let rows = client
            .query(
                "SELECT users.id, users.username,
                        EXISTS (
                            SELECT 1 FROM chat_favourites favourite
                             WHERE favourite.user_id = $1
                               AND favourite.favourite_id = users.id
                        ) AS favourite
                   FROM users
                   JOIN user_roles ON user_roles.user_id = users.id
                   JOIN roles ON roles.id = user_roles.role_id
                  WHERE roles.name = 'chat'
                    AND users.id <> $1
                  ORDER BY lower(users.username)",
                &[&requester_id],
            )
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| Contact {
                id: row.get(0),
                name: row.get(1),
                favourite: row.get(2),
            })
            .collect())
    })
    .await
}

/// Add or remove one contact from the reader's favourites.
///
/// The target has to be somebody the reader may address: another user holding the chat role.
/// Repeating the same call is harmless, so a retried request does not need a different answer.
pub async fn set_favourite(
    client: &Client,
    requester: &str,
    name: &str,
    favourite: bool,
) -> Result<(), ChatError> {
    let name = name.to_string();
    in_session(client, requester, move |requester_id| async move {
        let target = client
            .query_opt(
                "SELECT users.id
                   FROM users
                   JOIN user_roles ON user_roles.user_id = users.id
                   JOIN roles ON roles.id = user_roles.role_id
                  WHERE roles.name = 'chat'
                    AND users.username = $1",
                &[&name],
            )
            .await?
            .map(|row| row.get::<_, i32>(0));
        let Some(target) = target else {
            return Err(ChatError::not_found(format!(
                "no chat contact named {name}"
            )));
        };
        if target == requester_id {
            return Err(ChatError::bad_request("you cannot favourite yourself"));
        }

        if favourite {
            client
                .execute(
                    "INSERT INTO chat_favourites (user_id, favourite_id)
                     VALUES ($1, $2)
                     ON CONFLICT (user_id, favourite_id) DO NOTHING",
                    &[&requester_id, &target],
                )
                .await?;
        } else {
            client
                .execute(
                    "DELETE FROM chat_favourites
                      WHERE user_id = $1 AND favourite_id = $2",
                    &[&requester_id, &target],
                )
                .await?;
        }
        Ok(())
    })
    .await
}

/// Store or refresh the browser subscription for this reader. An endpoint already owned by
/// another reader is left alone: a subscription is a capability belonging to the browser that
/// created it.
pub async fn save_push_subscription(
    client: &Client,
    requester: &str,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
) -> Result<(), ChatError> {
    let endpoint = endpoint.to_string();
    let p256dh = p256dh.to_string();
    let auth = auth.to_string();
    in_session(client, requester, move |requester_id| async move {
        client
            .execute(
                "INSERT INTO chat_push_subscriptions (user_id, endpoint, p256dh, auth)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (endpoint) DO UPDATE
                    SET p256dh = EXCLUDED.p256dh,
                        auth = EXCLUDED.auth
                  WHERE chat_push_subscriptions.user_id = $1",
                &[&requester_id, &endpoint, &p256dh, &auth],
            )
            .await?;
        Ok(())
    })
    .await
}

/// Remove the reader's own subscription, when its browser has unsubscribed or revoked it. The
/// table's policy scopes this to the caller's rows.
pub async fn remove_push_subscription(
    client: &Client,
    requester: &str,
    endpoint: &str,
) -> Result<(), ChatError> {
    let endpoint = endpoint.to_string();
    in_session(client, requester, move |_| async move {
        client
            .execute(
                "DELETE FROM chat_push_subscriptions WHERE endpoint = $1",
                &[&endpoint],
            )
            .await?;
        Ok(())
    })
    .await
}

/// Forget an endpoint the push service says is gone. This runs after the sender's transaction,
/// so it uses the definer function rather than the table policy: the row belongs to the
/// recipient, not to the sender who learned it expired.
pub async fn forget_push_subscription(client: &Client, endpoint: &str) -> Result<(), ChatError> {
    client
        .query_one("SELECT chat_push_forget($1)", &[&endpoint])
        .await?;
    Ok(())
}

pub async fn create(
    client: &Client,
    requester: &str,
    body: &str,
    recipient_names: &[String],
    reply_to_id: Option<i32>,
) -> Result<CreatedMessage, ChatError> {
    let recipients = chat_recipients(client, recipient_names).await?;

    let mut wanted: Vec<&str> = recipient_names.iter().map(String::as_str).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let found: Vec<&str> = recipients.iter().map(|(_, name)| name.as_str()).collect();
    let missing: Vec<&str> = wanted
        .into_iter()
        .filter(|name| !found.contains(name))
        .collect();
    if !missing.is_empty() {
        return Err(ChatError::bad_request(format!(
            "not a chat recipient: {}",
            missing.join(", ")
        )));
    }

    let mut recipient_ids: Vec<i32> = recipients.into_iter().map(|(id, _)| id).collect();
    recipient_ids.sort_unstable();
    recipient_ids.dedup();

    let (text, participants, emails, push) =
        in_session(client, requester, move |requester_id| async move {
        if let Some(parent) = reply_to_id {
            let visible = client
                .query_opt("SELECT 1 FROM messages WHERE id = $1", &[&parent])
                .await?;
            if visible.is_none() {
                return Err(ChatError::bad_request(
                    "the message being replied to is not one you can see",
                ));
            }
        }

        let row = client
            .query_one(
                "INSERT INTO messages (sender_id, body, reply_to_id)
                 VALUES ($1, $2, $3)
                 RETURNING id",
                &[&requester_id, &body, &reply_to_id],
            )
            .await?;
        let id: i32 = row.get(0);

        client
            .execute(
                "INSERT INTO message_recipients (message_id, user_id, sender_id)
                 SELECT $1, unnest($2::integer[]), $3",
                &[&id, &recipient_ids, &requester_id],
            )
            .await?;

        let text = fetch_message_text(client, id).await?;
        let participants = fetch_participants(client, id).await?;
        let emails = fetch_email_targets(client, id).await?;
        let push = fetch_push_targets(client, id).await?;
        Ok((text, participants, emails, push))
    })
    .await?;

    Ok(CreatedMessage {
        message: serde_json::from_str(&text)?,
        participants,
        emails,
        push,
    })
}

pub async fn edit_body(
    client: &Client,
    requester: &str,
    id: i32,
    body: &str,
) -> Result<UpdatedMessage, ChatError> {
    in_session(client, requester, move |requester_id| async move {
        let changed = client
            .execute(
                "UPDATE messages
                    SET body = $2, edited_at = CURRENT_TIMESTAMP
                  WHERE id = $1
                    AND sender_id = $3
                    AND NOT deleted",
                &[&id, &body, &requester_id],
            )
            .await?;
        if changed == 0 {
            return Err(ChatError::not_found(format!(
                "message {id} is not one you may edit"
            )));
        }
        updated(client, id).await
    })
    .await
}

pub async fn soft_delete(
    client: &Client,
    requester: &str,
    id: i32,
) -> Result<UpdatedMessage, ChatError> {
    in_session(client, requester, move |requester_id| async move {
        let changed = client
            .execute(
                "UPDATE messages
                    SET deleted = true,
                        deleted_at = CURRENT_TIMESTAMP,
                        body = ''
                  WHERE id = $1
                    AND sender_id = $2
                    AND NOT deleted",
                &[&id, &requester_id],
            )
            .await?;
        if changed == 0 {
            return Err(ChatError::not_found(format!(
                "message {id} is not one you may delete"
            )));
        }
        updated(client, id).await
    })
    .await
}

pub async fn mark_read(
    client: &Client,
    requester: &str,
    ids: &[i32],
) -> Result<Vec<UpdatedMessage>, ChatError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    in_session(client, requester, move |requester_id| async move {
        let rows = client
            .query(
                "UPDATE message_recipients
                    SET read_at = CURRENT_TIMESTAMP
                  WHERE user_id = $1
                    AND message_id = ANY($2::integer[])
                    AND read_at IS NULL
                  RETURNING message_id",
                &[&requester_id, &ids.to_vec()],
            )
            .await?;

        let mut changed = Vec::with_capacity(rows.len());
        for row in rows {
            changed.push(updated(client, row.get(0)).await?);
        }
        Ok(changed)
    })
    .await
}

pub async fn add_reaction(
    client: &Client,
    requester: &str,
    id: i32,
    emoji: &str,
) -> Result<UpdatedMessage, ChatError> {
    in_session(client, requester, move |requester_id| async move {
        let visible = client
            .query_opt(
                "SELECT 1 FROM messages WHERE id = $1 AND NOT deleted",
                &[&id],
            )
            .await?;
        if visible.is_none() {
            return Err(ChatError::not_found(format!(
                "message {id} is not one you may react to"
            )));
        }
        client
            .execute(
                "INSERT INTO message_reactions (message_id, user_id, emoji)
                 VALUES ($1, $2, $3)
                 ON CONFLICT (message_id, user_id, emoji) DO NOTHING",
                &[&id, &requester_id, &emoji],
            )
            .await?;
        updated(client, id).await
    })
    .await
}

pub async fn remove_reaction(
    client: &Client,
    requester: &str,
    id: i32,
    emoji: &str,
) -> Result<UpdatedMessage, ChatError> {
    in_session(client, requester, move |requester_id| async move {
        client
            .execute(
                "DELETE FROM message_reactions
                  WHERE message_id = $1 AND user_id = $2 AND emoji = $3",
                &[&id, &requester_id, &emoji],
            )
            .await?;
        updated(client, id).await
    })
    .await
}

pub async fn add_attachment(
    client: &Client,
    requester: &str,
    id: i32,
    attachment: AttachmentInput,
) -> Result<UpdatedMessage, ChatError> {
    in_session(client, requester, move |requester_id| async move {
        let owned = client
            .query_opt(
                "SELECT 1 FROM messages
                  WHERE id = $1 AND sender_id = $2 AND NOT deleted",
                &[&id, &requester_id],
            )
            .await?;
        if owned.is_none() {
            return Err(ChatError::not_found(format!(
                "message {id} is not one you may attach a file to"
            )));
        }
        client
            .execute(
                "INSERT INTO chat_multimedia
                     (id, message_id, filename, mime_type, size_bytes, extension)
                 VALUES ($1, $2, $3, $4, $5, $6)",
                &[
                    &attachment.id,
                    &id,
                    &attachment.filename,
                    &attachment.mime_type,
                    &attachment.size_bytes,
                    &attachment.extension,
                ],
            )
            .await?;
        updated(client, id).await
    })
    .await
}

pub async fn media(
    client: &Client,
    requester: &str,
    id: Uuid,
) -> Result<MediaRecord, ChatError> {
    in_session(client, requester, move |_| async move {
        let row = client
            .query_opt(
                "SELECT attachment.filename, attachment.mime_type,
                        attachment.extension, attachment.size_bytes
                   FROM chat_multimedia attachment
                   JOIN messages message ON message.id = attachment.message_id
                  WHERE attachment.id = $1
                    AND NOT message.deleted",
                &[&id],
            )
            .await?;
        row.map(|row| MediaRecord {
            filename: row.get(0),
            mime_type: row.get(1),
            extension: row.get(2),
            size_bytes: row.get(3),
        })
        .ok_or_else(|| ChatError::not_found("that attachment is not there"))
    })
    .await
}

fn notification_preferences_from_row(row: Row) -> NotificationPreferences {
    NotificationPreferences {
        method: row.get(0),
        frequency: row.get(1),
        email: row.get(2),
        muted_until: row.get(3),
    }
}

const PREFERENCES_SELECT: &str = "SELECT method, frequency, email,
       (EXTRACT(EPOCH FROM muted_until) * 1000)::bigint
  FROM chat_notification_prefs
 WHERE user_id = $1";

pub async fn preferences(
    client: &Client,
    requester: &str,
) -> Result<NotificationPreferences, ChatError> {
    in_session(client, requester, |requester_id| async move {
        let row = client
            .query_opt(PREFERENCES_SELECT, &[&requester_id])
            .await?;
        Ok(row
            .map(notification_preferences_from_row)
            .unwrap_or_default())
    })
    .await
}

pub async fn save_preferences(
    client: &Client,
    requester: &str,
    preferences: &NotificationPreferences,
) -> Result<NotificationPreferences, ChatError> {
    in_session(client, requester, move |requester_id| async move {
        // RETURNING, rather than handing back what was sent: the mute is not part of the
        // settings form and must survive a save of the method, frequency and address.
        let row = client
            .query_one(
                "INSERT INTO chat_notification_prefs (user_id, method, frequency, email)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (user_id) DO UPDATE
                    SET method = EXCLUDED.method,
                        frequency = EXCLUDED.frequency,
                        email = EXCLUDED.email,
                        updated_at = CURRENT_TIMESTAMP
                 RETURNING method, frequency, email,
                       (EXTRACT(EPOCH FROM muted_until) * 1000)::bigint",
                &[
                    &requester_id,
                    &preferences.method,
                    &preferences.frequency,
                    &preferences.email,
                ],
            )
            .await?;
        Ok(notification_preferences_from_row(row))
    })
    .await
}

/// Mute notifications for `minutes`, counting from the current mute's end when it is still in
/// the future, so choosing a longer duration extends the mute rather than shortening it.
pub async fn mute_notifications(
    client: &Client,
    requester: &str,
    minutes: i32,
) -> Result<NotificationPreferences, ChatError> {
    in_session(client, requester, move |requester_id| async move {
        let row = client
            .query_one(
                "INSERT INTO chat_notification_prefs (user_id, muted_until)
                 VALUES ($1, CURRENT_TIMESTAMP + make_interval(mins => $2::integer))
                 ON CONFLICT (user_id) DO UPDATE
                    SET muted_until = GREATEST(
                            COALESCE(chat_notification_prefs.muted_until, CURRENT_TIMESTAMP),
                            CURRENT_TIMESTAMP
                        ) + make_interval(mins => $2::integer),
                        updated_at = CURRENT_TIMESTAMP
                 RETURNING method, frequency, email,
                       (EXTRACT(EPOCH FROM muted_until) * 1000)::bigint",
                &[&requester_id, &minutes],
            )
            .await?;
        Ok(notification_preferences_from_row(row))
    })
    .await
}

pub async fn unmute_notifications(
    client: &Client,
    requester: &str,
) -> Result<NotificationPreferences, ChatError> {
    in_session(client, requester, |requester_id| async move {
        client
            .execute(
                "UPDATE chat_notification_prefs
                    SET muted_until = NULL,
                        updated_at = CURRENT_TIMESTAMP
                  WHERE user_id = $1",
                &[&requester_id],
            )
            .await?;
        let row = client
            .query_opt(PREFERENCES_SELECT, &[&requester_id])
            .await?;
        Ok(row
            .map(notification_preferences_from_row)
            .unwrap_or_default())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> ChatMessage {
        ChatMessage {
            id: 7,
            sender: UserRef {
                id: 1,
                name: "alice".to_string(),
            },
            body: "hello".to_string(),
            created_at: 1,
            edited_at: None,
            deleted: false,
            reply_to_id: Some(3),
            reply_to: Some(ReplyRef {
                id: 3,
                sender: "bob".to_string(),
                body: "earlier".to_string(),
                deleted: false,
                attachments: Vec::new(),
            }),
            recipients: vec![
                Recipient {
                    id: 1,
                    name: "alice".to_string(),
                    read_at: None,
                },
                Recipient {
                    id: 2,
                    name: "bob".to_string(),
                    read_at: Some(5),
                },
            ],
            reactions: Vec::new(),
            attachments: Vec::new(),
        }
    }

    #[test]
    fn the_sender_sees_the_whole_message() {
        assert_eq!(message().for_viewer("alice"), message());
    }

    #[test]
    fn a_recipient_sees_only_their_own_receipt_and_no_parent_text() {
        let view = message().for_viewer("bob");
        assert_eq!(view.recipients.len(), 1);
        assert_eq!(view.recipients[0].name, "bob");
        assert_eq!(view.recipients[0].read_at, Some(5));
        assert_eq!(view.reply_to_id, Some(3));
        assert!(view.reply_to.is_none());
    }

    #[test]
    fn an_outsider_is_not_handed_the_other_recipients() {
        let view = message().for_viewer("carol");
        assert!(view.recipients.is_empty());
    }
}
