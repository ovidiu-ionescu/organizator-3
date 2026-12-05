-- The visible history, newest first, one JSON document per row.
--
-- RLS has already limited both `messages` and `message_recipients` to what the caller may read:
-- the sender sees every recipient of their messages and their read receipts, a recipient sees
-- their own receipt row only. The JSON is assembled in the database so a page of messages costs
-- one query rather than one per message for recipients, reactions and attachments.
--
-- Parameters:
--   $1 sender id filter, $2 recipient id filter, $3 before id, $4 from timestamp,
--   $5 to timestamp (exclusive), $6 body search, $7 "with" user id, $8 limit.
-- The timestamps arrive as text so the caller does not need a date type dependency; the inner
-- cast is explicit for that reason.
SELECT json_build_object(
    'id', message.id,
    'sender', json_build_object('id', message.sender_id, 'name', sender.username),
    'body', CASE WHEN message.deleted THEN '' ELSE message.body END,
    'createdAt', (EXTRACT(EPOCH FROM message.created_at) * 1000)::bigint,
    'editedAt', CASE
        WHEN message.edited_at IS NULL THEN NULL
        ELSE (EXTRACT(EPOCH FROM message.edited_at) * 1000)::bigint
    END,
    'deleted', message.deleted,
    'replyToId', message.reply_to_id,
    'replyTo', (
        SELECT json_build_object(
            'id', parent.id,
            'sender', parent_sender.username,
            'body', CASE WHEN parent.deleted THEN '' ELSE parent.body END,
            'deleted', parent.deleted,
            'attachments', COALESCE((
                SELECT json_agg(json_build_object(
                    'id', attachment.id,
                    'filename', attachment.filename,
                    'mimeType', attachment.mime_type,
                    'sizeBytes', attachment.size_bytes
                ) ORDER BY attachment.created_at, attachment.id)
                FROM chat_multimedia attachment
                WHERE attachment.message_id = parent.id
            ), '[]'::json)
        )
        FROM messages parent
        JOIN users parent_sender ON parent_sender.id = parent.sender_id
        WHERE parent.id = message.reply_to_id
    ),
    'recipients', COALESCE((
        SELECT json_agg(json_build_object(
            'id', recipient.user_id,
            'name', recipient_user.username,
            'readAt', CASE
                WHEN recipient.read_at IS NULL THEN NULL
                ELSE (EXTRACT(EPOCH FROM recipient.read_at) * 1000)::bigint
            END
        ) ORDER BY recipient_user.username)
        FROM message_recipients recipient
        JOIN users recipient_user ON recipient_user.id = recipient.user_id
        WHERE recipient.message_id = message.id
    ), '[]'::json),
    'reactions', COALESCE((
        SELECT json_agg(json_build_object(
            'emoji', grouped.emoji,
            'users', grouped.users
        ) ORDER BY grouped.emoji)
        FROM (
            SELECT reaction.emoji,
                   json_agg(json_build_object(
                       'id', reaction.user_id,
                       'name', reaction_user.username
                   ) ORDER BY reaction_user.username) AS users
            FROM message_reactions reaction
            JOIN users reaction_user ON reaction_user.id = reaction.user_id
            WHERE reaction.message_id = message.id
            GROUP BY reaction.emoji
        ) grouped
    ), '[]'::json),
    'attachments', COALESCE((
        SELECT json_agg(json_build_object(
            'id', attachment.id,
            'filename', attachment.filename,
            'mimeType', attachment.mime_type,
            'sizeBytes', attachment.size_bytes
        ) ORDER BY attachment.created_at, attachment.id)
        FROM chat_multimedia attachment
        WHERE attachment.message_id = message.id
    ), '[]'::json)
)::text AS message
FROM messages message
JOIN users sender ON sender.id = message.sender_id
WHERE ($1::integer IS NULL OR message.sender_id = $1)
  AND ($2::integer IS NULL OR EXISTS (
        SELECT 1 FROM message_recipients filter_recipient
        WHERE filter_recipient.message_id = message.id
          AND filter_recipient.user_id = $2
  ))
  AND ($3::integer IS NULL OR message.id < $3)
  AND ($4::text IS NULL OR message.created_at >= $4::text::timestamptz)
  AND ($5::text IS NULL OR message.created_at < $5::text::timestamptz)
  AND ($6::text IS NULL OR strpos(lower(message.body), lower($6::text)) > 0)
  AND ($7::integer IS NULL OR message.sender_id = $7 OR EXISTS (
        SELECT 1 FROM message_recipients with_recipient
        WHERE with_recipient.message_id = message.id
          AND with_recipient.user_id = $7
  ))
ORDER BY message.id DESC
LIMIT $8::bigint
