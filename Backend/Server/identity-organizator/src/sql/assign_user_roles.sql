-- The ids were checked against roles before the user was inserted; the unique pair means a
-- duplicate id in the request would fail, so the handler sends a sorted, de-duplicated list.
INSERT INTO user_roles (user_id, role_id)
SELECT $1, unnest($2::bigint[]);
