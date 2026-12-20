-- Run inside the transaction after set_requester.sql. The users insert policy requires
-- organizator.current_user_is_admin, which set_current_user() sets from the requester's roles.
INSERT INTO users (username, password_hash, email, email_verified)
VALUES ($1::text, $2::text, $3::text, false)
RETURNING id;
