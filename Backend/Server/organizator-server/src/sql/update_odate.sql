-- Update one of the caller's own calendar entries.
--
-- $1 odate.id
-- $2 start_time (epoch milliseconds)
-- $3 end_time   (epoch milliseconds)
-- $4 description
-- $5 memo_text
-- $6 location_id, or NULL
-- $7 odate_type id, or NULL
-- $8 file ids (uuid[]), or NULL — NULL leaves the attachments as they are; an array replaces them
--
-- The whole entry, not a field of it: the form that sends this holds every field anyway, so a
-- caller that knows which parts changed would be a second way of saying the same thing, with
-- two chances to disagree.
--
-- The parameters are given their types in `requested`, once, for the reason create_odate.sql
-- sets out: left to inference, a comparison between two of them resolves to TEXT while the
-- columns they are written to want BIGINT, and Postgres refuses the statement.
--
-- The owner is the id set_current_user placed in the session. db.rs has already resolved the
-- token into it for every statement of the request, so there is no name to resolve again here.
--
-- An entry that is not the caller's is refused as though it did not exist, so a caller cannot
-- find out which ids belong to other people by trying to change them. The location and the type
-- have to be the caller's own for the reason create_odate.sql gives.
--
-- Files are replaced as a set when an array is given: files named in it are linked to this entry
-- and files previously linked to it but no longer named are unlinked. A file may only be named
-- when it is the caller's own and is either free or already linked to this entry; anything else
-- refuses the whole update, so neither the entry nor any attachment changes. A NULL (a caller
-- that did not send the field at all) leaves the attachments untouched.

WITH requested AS (
  SELECT
    $2::BIGINT AS start_time,
    $3::BIGINT AS end_time,
    $4::TEXT AS description,
    $5::TEXT AS memo_text,
    $6::INTEGER AS location_id,
    $7::INTEGER AS type_id,
    $8::UUID[] AS file_ids
),
current_user_row AS (
  SELECT (current_setting('organizator.current_user'))::INTEGER AS user_id
),
own_entry AS (
  SELECT odate.id
  FROM odate
  WHERE odate.id = $1
    AND odate.user_id = (SELECT user_id FROM current_user_row)
),
own_location AS (
  SELECT location.id
  FROM location
  CROSS JOIN requested
  WHERE location.id = requested.location_id
    AND location.user_id = (SELECT user_id FROM current_user_row)
),
own_type AS (
  SELECT odate_type.id
  FROM odate_type
  CROSS JOIN requested
  WHERE odate_type.id = requested.type_id
    AND odate_type.user_id = (SELECT user_id FROM current_user_row)
),
requested_files AS (
  SELECT DISTINCT file.id
  FROM requested
  CROSS JOIN LATERAL unnest(requested.file_ids) AS file(id)
),
valid_files AS (
  SELECT filestore.id
  FROM filestore
  CROSS JOIN current_user_row
  WHERE filestore.id IN (SELECT id FROM requested_files)
    AND filestore.user_id = current_user_row.user_id
    AND (
      filestore.odate_id IS NULL
      OR filestore.odate_id IN (SELECT id FROM own_entry)
    )
),
bad_file AS (
  SELECT 1
  WHERE (SELECT count(*) FROM requested_files) <> (SELECT count(*) FROM valid_files)
),
updated AS (
  UPDATE odate
  SET
    start_time = requested.start_time,
    end_time = requested.end_time,
    description = requested.description,
    memo_text = requested.memo_text,
    location_id = (SELECT id FROM own_location),
    type = (SELECT id FROM own_type)
  FROM requested
  WHERE odate.id IN (SELECT id FROM own_entry)
    AND requested.end_time > requested.start_time
    AND (requested.location_id IS NULL OR EXISTS (SELECT 1 FROM own_location))
    AND (requested.type_id IS NULL OR EXISTS (SELECT 1 FROM own_type))
    AND NOT EXISTS (SELECT 1 FROM bad_file)
  RETURNING odate.id
),
synced_files AS (
  UPDATE filestore
  SET odate_id = CASE
      WHEN filestore.id IN (SELECT id FROM requested_files)
        THEN (SELECT id FROM own_entry)
      ELSE NULL
    END
  FROM requested
  WHERE requested.file_ids IS NOT NULL
    AND EXISTS (SELECT 1 FROM updated)
    AND NOT EXISTS (SELECT 1 FROM bad_file)
    AND filestore.user_id = (SELECT user_id FROM current_user_row)
    AND (
      filestore.odate_id IN (SELECT id FROM own_entry)
      OR filestore.id IN (SELECT id FROM valid_files)
    )
  RETURNING filestore.id
)
SELECT
  json_build_object(
    'outcome',
    CASE
      -- A guard rather than an expected outcome: the setting is placed before this runs, so
      -- there is no name here left to fail to resolve.
      WHEN (SELECT user_id FROM current_user_row) IS NULL THEN 'no_owner'
      -- Checked before the values, so a caller who cannot touch this entry learns nothing
      -- about whether the times or the location in their request would have been accepted.
      WHEN NOT EXISTS (SELECT 1 FROM own_entry) THEN 'no_entry'
      WHEN requested.end_time <= requested.start_time THEN 'bad_interval'
      WHEN requested.location_id IS NOT NULL
        AND NOT EXISTS (SELECT 1 FROM own_location) THEN 'bad_location'
      WHEN requested.type_id IS NOT NULL
        AND NOT EXISTS (SELECT 1 FROM own_type) THEN 'bad_type'
      WHEN EXISTS (SELECT 1 FROM bad_file) THEN 'bad_file'
      WHEN EXISTS (SELECT 1 FROM updated) THEN 'updated'
      ELSE 'refused'
    END
  )::TEXT AS json
FROM requested;
