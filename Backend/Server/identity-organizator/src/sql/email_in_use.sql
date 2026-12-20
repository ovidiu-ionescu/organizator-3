-- $1 email, $2 user id to exclude (nullable)
SELECT EXISTS (
  SELECT 1
  FROM users
  WHERE email IS NOT NULL
    AND lower(email) = lower($1::text)
    AND id IS DISTINCT FROM $2::integer
) AS in_use;
