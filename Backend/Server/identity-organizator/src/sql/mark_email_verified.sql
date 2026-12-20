-- $1 user_id
UPDATE users SET email_verified = true WHERE id = $1::integer;
