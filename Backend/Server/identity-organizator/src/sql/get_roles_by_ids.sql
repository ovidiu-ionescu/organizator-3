-- The roles a new user is being given, so an id that does not exist is refused rather than
-- silently dropped by the insert.
SELECT id
FROM roles
WHERE id = ANY($1::bigint[]);
