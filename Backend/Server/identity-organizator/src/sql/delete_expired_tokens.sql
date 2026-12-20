DELETE FROM account_tokens WHERE expires_at < now() - interval '1 day';
