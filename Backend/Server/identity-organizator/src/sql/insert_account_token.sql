-- $1 token_hash, $2 user_id, $3 purpose, $4 email (nullable), $5 ttl_seconds
INSERT INTO account_tokens (token_hash, user_id, purpose, email, expires_at)
VALUES (
  $1::bytea,
  $2::integer,
  $3::text,
  $4::text,
  now() + ($5::bigint * interval '1 second')
);
