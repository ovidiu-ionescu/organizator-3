-- $1 email, $2 user_id
UPDATE users SET email = $1::text, email_verified = false WHERE id = $2::integer;
