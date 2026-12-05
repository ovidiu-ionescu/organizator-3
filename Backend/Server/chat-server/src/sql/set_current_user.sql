-- The caller's id, also stored in the transaction-local setting the RLS policies read.
SELECT set_current_user($1)
