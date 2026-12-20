-- $1 username
SELECT id, email, email_verified
FROM users
WHERE username = $1::text;
