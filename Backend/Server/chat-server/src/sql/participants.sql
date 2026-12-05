-- The sender and recipients of a message, by username, for addressing real-time updates.
-- chat_participants answers only when the caller takes part in the message.
SELECT username FROM chat_participants($1)
