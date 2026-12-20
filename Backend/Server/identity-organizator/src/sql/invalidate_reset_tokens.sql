-- $1 username
DELETE FROM account_tokens t
USING users u
WHERE t.user_id = u.id
  AND u.username = $1::text
  AND t.purpose = 'password_reset';
