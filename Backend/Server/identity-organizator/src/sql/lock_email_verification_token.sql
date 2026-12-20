-- $1 token_hash
SELECT t.user_id, t.email AS token_email, u.username, u.email AS current_email
FROM account_tokens t
JOIN users u ON u.id = t.user_id
WHERE t.token_hash = $1::bytea
  AND t.purpose = 'verify_email'
  AND t.used_at IS NULL
  AND t.expires_at > now()
FOR UPDATE OF t;
