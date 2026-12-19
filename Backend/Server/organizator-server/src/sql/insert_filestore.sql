-- $1 uuid (no extension)
-- $2 filename
-- $3 memo_group_id
-- $4 uploaded_on
-- $5 memo_id (nullable)
--
-- The memo id is kept only when the requester may write that memo (owner = 3, shared writer =
-- 2); an id that is stale or not theirs leaves the file unlinked rather than failing the upload.
-- The memo_write path links files whose links are in the text anyway, so a file whose memo did
-- not exist yet when it was uploaded is picked up when the memo is saved.
INSERT INTO
  filestore(id, user_id, filename, memo_group_id, uploaded_on, memo_id)
SELECT
  $1,
  users.id,
  $2,
  memo_group.id,
  $4,
  CASE
    WHEN $5::integer IS NULL THEN NULL
    WHEN get_memo_access_level_for_requester($5::integer) >= 2 THEN $5::integer
    ELSE NULL
  END
FROM users LEFT JOIN memo_group ON users.id = memo_group.user_id AND memo_group.id = $3
WHERE users.id = current_setting('organizator.current_user'::text)::integer
