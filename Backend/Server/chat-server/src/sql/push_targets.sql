-- The recipients who asked for browser notifications, with every device they subscribed. The
-- database function returns rows only to the sender of the message.
SELECT username, endpoint, p256dh, auth FROM chat_push_targets($1)
