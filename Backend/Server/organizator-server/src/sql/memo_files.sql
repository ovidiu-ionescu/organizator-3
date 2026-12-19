-- $1 memo_id
SELECT id, filename
FROM filestore
WHERE memo_id = $1
ORDER BY uploaded_on NULLS LAST, id;
