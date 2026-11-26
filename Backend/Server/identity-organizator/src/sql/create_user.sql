-- Run inside the transaction after set_requester.sql. The users insert policy requires
-- organizator.current_user_is_admin, which set_current_user() sets from the requester's roles.
INSERT INTO users (username, password_hash)
VALUES ($1, $2)
RETURNING id;
