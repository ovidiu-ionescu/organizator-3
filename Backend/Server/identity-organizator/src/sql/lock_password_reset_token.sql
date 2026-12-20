-- $1 token_hash
SELECT t.user_id, u.username
FROM account_tokens t
JOIN users u ON u.id = t.user_id
WHERE t.token_hash = $1::bytea
  AND t.purpose = 'password_reset'
  AND t.used_at IS NULL
  AND t.expires_at > now()
FOR UPDATE OF t;
