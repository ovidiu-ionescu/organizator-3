-- $1 user_id
DELETE FROM account_tokens WHERE user_id = $1::integer;
