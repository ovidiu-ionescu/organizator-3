-- One message in the same JSON shape the history uses. RLS decides whether it exists for this
-- caller, so "not yours" and "not there" are the same answer.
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
WHERE message.id = $1
