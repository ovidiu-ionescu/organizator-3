-- $1 user_id, $2 purpose, $3 cooldown_seconds
SELECT EXISTS (
  SELECT 1
  FROM account_tokens
  WHERE user_id = $1::integer
    AND purpose = $2::text
    AND created_at > now() - ($3::bigint * interval '1 second')
) AS recent;
