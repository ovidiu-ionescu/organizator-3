-- The recipients who asked for email, with the address and frequency they chose. The database
-- function returns rows only to the sender of the message.
SELECT username, email, frequency FROM chat_email_targets($1)
