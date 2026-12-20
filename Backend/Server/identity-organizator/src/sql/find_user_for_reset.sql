-- $1 identifier as typed (username or email), $2 lower-cased identifier for email comparison
SELECT id, email, email_verified
FROM users
WHERE username = $1::text
   OR (email IS NOT NULL AND email <> '' AND lower(email) = $2::text)
ORDER BY (username = $1::text) DESC, id
LIMIT 1;
