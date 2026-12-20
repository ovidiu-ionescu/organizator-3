-- $1 user_id, $2 purpose
DELETE FROM account_tokens
WHERE user_id = $1::integer AND purpose = $2::text;
