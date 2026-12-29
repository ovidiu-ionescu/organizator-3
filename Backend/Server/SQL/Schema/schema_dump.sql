--
-- PostgreSQL database dump
--

\restrict ZyQlJKFyRedw7BjfMjo9dF2VLEXwu7CdCaFDItk03h2gTHUa3ff98j64Ls4OCTK

-- Dumped from database version 18.3 (Debian 18.3-1.pgdg13+1)
-- Dumped by pg_dump version 18.3 (Debian 18.3-1.pgdg13+1)

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

--
-- Name: unaccent; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS unaccent WITH SCHEMA public;


--
-- Name: EXTENSION unaccent; Type: COMMENT; Schema: -; Owner: 
--

COMMENT ON EXTENSION unaccent IS 'text search dictionary that removes accents';


--
-- Name: chat_email_targets(integer); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.chat_email_targets(p_message_id integer) RETURNS TABLE(user_id integer, username text, email text, frequency text)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path TO 'public', 'pg_temp'
    AS $$
    SELECT prefs.user_id, users.username, prefs.email, prefs.frequency
    FROM message_recipients
    JOIN chat_notification_prefs prefs ON prefs.user_id = message_recipients.user_id
    JOIN users ON users.id = message_recipients.user_id
    WHERE message_recipients.message_id = p_message_id
      AND prefs.method = 'email'
      AND prefs.email IS NOT NULL
      AND prefs.email <> ''
      AND (prefs.muted_until IS NULL OR prefs.muted_until <= CURRENT_TIMESTAMP)
      AND EXISTS (
          SELECT 1 FROM messages
          WHERE messages.id = p_message_id
            AND messages.sender_id =
                (current_setting('organizator.current_user'))::integer
      )
    ORDER BY users.username;
$$;


ALTER FUNCTION public.chat_email_targets(p_message_id integer) OWNER TO postgres;

--
-- Name: chat_participants(integer); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.chat_participants(p_message_id integer) RETURNS TABLE(username text)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path TO 'public', 'pg_temp'
    AS $$
    WITH me AS (
        SELECT (current_setting('organizator.current_user'))::integer AS id
    ),
    message AS (
        SELECT sender_id FROM messages WHERE messages.id = p_message_id
    )
    SELECT users.username
    FROM users, me, message
    WHERE (message.sender_id = me.id
           OR EXISTS (
               SELECT 1 FROM message_recipients
               WHERE message_recipients.message_id = p_message_id
                 AND message_recipients.user_id = me.id
           ))
      AND (users.id = message.sender_id
           OR users.id IN (
               SELECT message_recipients.user_id
               FROM message_recipients
               WHERE message_recipients.message_id = p_message_id
           ))
    ORDER BY users.username;
$$;


ALTER FUNCTION public.chat_participants(p_message_id integer) OWNER TO postgres;

--
-- Name: chat_push_forget(text); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.chat_push_forget(p_endpoint text) RETURNS void
    LANGUAGE sql SECURITY DEFINER
    SET search_path TO 'public', 'pg_temp'
    AS $$
    DELETE FROM chat_push_subscriptions WHERE endpoint = p_endpoint;
$$;


ALTER FUNCTION public.chat_push_forget(p_endpoint text) OWNER TO postgres;

--
-- Name: chat_push_targets(integer); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.chat_push_targets(p_message_id integer) RETURNS TABLE(user_id integer, username text, endpoint text, p256dh text, auth text)
    LANGUAGE sql STABLE SECURITY DEFINER
    SET search_path TO 'public', 'pg_temp'
    AS $$
    SELECT subscriptions.user_id, users.username,
           subscriptions.endpoint, subscriptions.p256dh, subscriptions.auth
    FROM message_recipients
    JOIN chat_notification_prefs prefs ON prefs.user_id = message_recipients.user_id
    JOIN chat_push_subscriptions subscriptions ON subscriptions.user_id = message_recipients.user_id
    JOIN users ON users.id = message_recipients.user_id
    WHERE message_recipients.message_id = p_message_id
      AND prefs.method = 'web'
      AND prefs.frequency = 'instant'
      AND (prefs.muted_until IS NULL OR prefs.muted_until <= CURRENT_TIMESTAMP)
      AND EXISTS (
          SELECT 1 FROM messages
          WHERE messages.id = p_message_id
            AND messages.sender_id =
                (current_setting('organizator.current_user'))::integer
      )
    ORDER BY users.username, subscriptions.endpoint;
$$;


ALTER FUNCTION public.chat_push_targets(p_message_id integer) OWNER TO postgres;

--
-- Name: chat_recipient_matches_message(); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.chat_recipient_matches_message() RETURNS trigger
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path TO 'public', 'pg_temp'
    AS $$
BEGIN
    IF TG_OP = 'UPDATE'
       AND (NEW.message_id IS DISTINCT FROM OLD.message_id
            OR NEW.sender_id IS DISTINCT FROM OLD.sender_id) THEN
        RAISE EXCEPTION 'a recipient row may only change its read receipt'
            USING ERRCODE = '2F003'; -- prohibited_sql_statement_attempted
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM messages
        WHERE messages.id = NEW.message_id
          AND messages.sender_id = NEW.sender_id
    ) THEN
        RAISE EXCEPTION 'message % does not belong to sender %', NEW.message_id, NEW.sender_id
            USING ERRCODE = '2F003';
    END IF;

    RETURN NEW;
END;
$$;


ALTER FUNCTION public.chat_recipient_matches_message() OWNER TO postgres;

--
-- Name: correct_all_seq(); Type: FUNCTION; Schema: public; Owner: organizator_prod
--

CREATE FUNCTION public.correct_all_seq() RETURNS integer
    LANGUAGE plpgsql
    AS $$
begin
perform correct_seq('fileshare_acl');
perform correct_seq('fileshare');
perform correct_seq('location');
perform correct_seq('memo_acl');
perform correct_seq('memo_group');
perform correct_seq('memo');
perform correct_seq('odate');
perform correct_seq('odate_type');
perform correct_seq('script');
perform correct_seq('user_group_detail');
perform correct_seq('user_group');
perform correct_seq('users');
return 0;
end;
$$;


ALTER FUNCTION public.correct_all_seq() OWNER TO organizator_prod;

--
-- Name: correct_seq(character varying); Type: FUNCTION; Schema: public; Owner: organizator_prod
--

CREATE FUNCTION public.correct_seq(character varying) RETURNS integer
    LANGUAGE plpgsql
    AS $_$
DECLARE
	tabname ALIAS FOR $1;
	mx int;
BEGIN
	EXECUTE 'SELECT max(id) + 1 FROM ' || quote_ident(tabname) INTO mx;

	EXECUTE 'ALTER SEQUENCE ' || tabname || '_id_seq RESTART WITH ' || mx;
	RETURN mx;
END;
$_$;


ALTER FUNCTION public.correct_seq(character varying) OWNER TO organizator_prod;

--
-- Name: create_default_memo_groups(integer); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.create_default_memo_groups(p_user_id integer) RETURNS void
    LANGUAGE plpgsql
    AS $$
  DECLARE
    v_user_group_id integer;
    v_memo_group_id_ro integer;
    v_memo_group_id_rw integer;
    v_user_name users.username%TYPE;

    ADMIN_ID CONSTANT integer := 1;
    READ_ONLY_ACCESS CONSTANT integer := 1;
    READ_WRITE_ACCESS CONSTANT integer := 2;
  BEGIN
    -- Fetch the user name
    SELECT username INTO v_user_name FROM users WHERE id = p_user_id;

    -- Create a user group for the user; admin will own it
    INSERT INTO user_group (id, user_group_name, user_id)
    VALUES (nextval('user_group_id_seq'), v_user_name || ' (Individual)', ADMIN_ID)
    RETURNING id INTO v_user_group_id;

    -- Add the user to the user group
    INSERT INTO user_group_detail (id, user_group_id, user_id)
    VALUES (nextval('user_group_detail_id_seq'), v_user_group_id, p_user_id);

    -- Create a read-only memo group for the user
    INSERT INTO memo_group (id, name, user_id, public)
    VALUES (nextval('memo_group_id_seq'), v_user_name || ' RO', ADMIN_ID, true)
    RETURNING id INTO v_memo_group_id_ro;

    -- Create a read-write memo group for the user
    INSERT INTO memo_group (id, name, user_id, public)
    VALUES (nextval('memo_group_id_seq'), v_user_name || ' RW', ADMIN_ID, true)
    RETURNING id INTO v_memo_group_id_rw;

    -- Grant read-only access to the user group for the read-only memo group
    INSERT INTO memo_acl (id, memo_group_id, user_group_id, access)
    VALUES (nextval('memo_acl_id_seq'), v_memo_group_id_ro, v_user_group_id, READ_ONLY_ACCESS);

    -- Grant read-write access to the user group for the read-write memo group
    INSERT INTO memo_acl (id, memo_group_id, user_group_id, access)
    VALUES (nextval('memo_acl_id_seq'), v_memo_group_id_rw, v_user_group_id, READ_WRITE_ACCESS);

  END;
$$;


ALTER FUNCTION public.create_default_memo_groups(p_user_id integer) OWNER TO postgres;

--
-- Name: create_default_memo_groups(integer, character varying); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.create_default_memo_groups(p_user_id integer, p_name character varying) RETURNS void
    LANGUAGE plpgsql
    AS $$
  DECLARE
    v_user_group_id integer;
    v_memo_group_id_ro integer;
    v_memo_group_id_rw integer;
    v_user_name users.username%TYPE;
    v_name users.username%TYPE;

    ADMIN_ID CONSTANT integer := 1;
    READ_ONLY_ACCESS CONSTANT integer := 1;
    READ_WRITE_ACCESS CONSTANT integer := 2;
  BEGIN
    -- Fetch the user name
    SELECT username INTO v_user_name FROM users WHERE id = p_user_id;
    v_name := COALESCE(p_name, v_user_name);

    -- Create a user group for the user; admin will own it
    INSERT INTO user_group (id, user_group_name, user_id)
    VALUES (nextval('user_group_id_seq'), v_name || ' (Individual)', ADMIN_ID)
    RETURNING id INTO v_user_group_id;

    -- Add the user to the user group
    INSERT INTO user_group_detail (id, user_group_id, user_id)
    VALUES (nextval('user_group_detail_id_seq'), v_user_group_id, p_user_id);

    -- Create a read-only memo group for the user
    INSERT INTO memo_group (id, name, user_id, public)
    VALUES (nextval('memo_group_id_seq'), v_name || ' RO', ADMIN_ID, true)
    RETURNING id INTO v_memo_group_id_ro;

    -- Create a read-write memo group for the user
    INSERT INTO memo_group (id, name, user_id, public)
    VALUES (nextval('memo_group_id_seq'), v_name || ' RW', ADMIN_ID, true)
    RETURNING id INTO v_memo_group_id_rw;

    -- Grant read-only access to the user group for the read-only memo group
    INSERT INTO memo_acl (id, memo_group_id, user_group_id, access)
    VALUES (nextval('memo_acl_id_seq'), v_memo_group_id_ro, v_user_group_id, READ_ONLY_ACCESS);

    -- Grant read-write access to the user group for the read-write memo group
    INSERT INTO memo_acl (id, memo_group_id, user_group_id, access)
    VALUES (nextval('memo_acl_id_seq'), v_memo_group_id_rw, v_user_group_id, READ_WRITE_ACCESS);

  END;
$$;


ALTER FUNCTION public.create_default_memo_groups(p_user_id integer, p_name character varying) OWNER TO postgres;

--
-- Name: file_user_access(uuid, character varying, integer); Type: FUNCTION; Schema: public; Owner: organizator_prod
--

CREATE FUNCTION public.file_user_access(i_id uuid, OUT o_requester_id integer, INOUT io_requester_name character varying, OUT o_user_id integer, OUT o_username character varying, OUT o_memo_group_id integer, i_min_required integer, OUT o_access integer) RETURNS record
    LANGUAGE plpgsql
    AS $$
  DECLARE
  BEGIN
    BEGIN
      -- 1) check the requester user exists
      SELECT users.id INTO STRICT o_requester_id FROM users WHERE users.username = io_requester_name;
      EXCEPTION 
        WHEN NO_DATA_FOUND THEN
          RAISE EXCEPTION 'user % not found', io_requester_name USING ERRCODE = '28000'; -- invalid_authorization_specification
        WHEN TOO_MANY_ROWS THEN
          RAISE EXCEPTION 'fetched more than one user for %', io_requester_name USING ERRCODE = '28000'; -- invalid_authorization_specification
    END;

    BEGIN
      SELECT filestore.user_id, filestore.memo_group_id, users.username INTO o_user_id, o_memo_group_id, o_username
      FROM filestore
      JOIN users ON filestore.user_id = users.id
      WHERE filestore.id = i_id;
      EXCEPTION 
        WHEN NO_DATA_FOUND THEN
          RAISE EXCEPTION 'file % not found', i_id USING ERRCODE = '02000'; -- no_data
    END;
    IF o_user_id = o_requester_id THEN
      o_access := 10;
      RETURN;
    END IF;

    -- if we are here the requester is not the file owner
    IF o_memo_group_id IS NULL THEN
      IF i_min_requred IS NOT NULL THEN
        RAISE EXCEPTION 'User % does not have permissions on file %', io_requester_name, i_id
          USING ERRCODE = '2F003'; -- prohibited_sql_statement_attempted
      ELSE
        o_access := 0;
        RETURN;
      END IF;
      
    END IF;
    -- check permission for user
    SELECT memo_group_user_access(o_memo_group_id, o_requester_id, i_min_required) INTO o_access;
  END; $$;


ALTER FUNCTION public.file_user_access(i_id uuid, OUT o_requester_id integer, INOUT io_requester_name character varying, OUT o_user_id integer, OUT o_username character varying, OUT o_memo_group_id integer, i_min_required integer, OUT o_access integer) OWNER TO organizator_prod;

--
-- Name: get_memo_access_level_for_requester(integer); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.get_memo_access_level_for_requester(p_memo_id integer) RETURNS integer
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_user_id integer;
  v_memo_group_id memo_group.id%TYPE;
  v_owner_id memo.user_id%TYPE;

  FULL_ACCESS CONSTANT integer := 3;

BEGIN
  v_user_id = (current_setting('organizator.current_user'::text))::integer;
  SELECT user_id, group_id INTO v_owner_id, v_memo_group_id FROM memo WHERE id = p_memo_id;
  IF v_user_id = v_owner_id THEN
    RETURN FULL_ACCESS; -- Owner has full access
  END IF;

  RETURN COALESCE(
    (SELECT access FROM memo_acl
     WHERE memo_group_id = v_memo_group_id
       AND user_group_id IN (
         SELECT user_group_id FROM user_group_detail WHERE user_id = v_user_id
       )
     ORDER BY access DESC
     LIMIT 1),
    0 -- No access if no matching ACL entry is found
  );

  END;
$$;


ALTER FUNCTION public.get_memo_access_level_for_requester(p_memo_id integer) OWNER TO postgres;

--
-- Name: memo_delete(integer, boolean); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.memo_delete(i_memo_id integer, i_delete_files boolean) RETURNS text
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_requester_id integer;
  v_owner_id integer;
  v_files json;
BEGIN
  v_requester_id := NULLIF(current_setting('organizator.current_user', true), '')::integer;

  SELECT memo.user_id INTO v_owner_id FROM public.memo WHERE memo.id = i_memo_id;
  IF v_owner_id IS NULL OR v_owner_id IS DISTINCT FROM v_requester_id THEN
    RETURN json_build_object('outcome', 'not_found')::text;
  END IF;

  IF COALESCE(i_delete_files, false) THEN
    WITH removed AS (
      DELETE FROM public.filestore
      WHERE memo_id = i_memo_id
      RETURNING id, filename
    )
    SELECT COALESCE(
      json_agg(json_build_object('id', id::text, 'filename', filename)),
      '[]'::json
    ) INTO v_files FROM removed;
  ELSE
    v_files := '[]'::json;
  END IF;

  DELETE FROM public.memo WHERE id = i_memo_id;
  IF NOT FOUND THEN
    RETURN json_build_object('outcome', 'not_found')::text;
  END IF;

  RETURN json_build_object('outcome', 'deleted', 'files', v_files)::text;
END;
$$;


ALTER FUNCTION public.memo_delete(i_memo_id integer, i_delete_files boolean) OWNER TO postgres;

--
-- Name: memo_group_user_access(integer, integer, integer); Type: FUNCTION; Schema: public; Owner: organizator_prod
--

CREATE FUNCTION public.memo_group_user_access(p_memo_group_id integer, p_user_id integer, p_min_required integer) RETURNS integer
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_access memo_acl.access%TYPE;
BEGIN
  SELECT MAX(memo_acl.access) INTO v_access
    FROM user_group,
         user_group_detail,
         memo_acl
   WHERE user_group.id = user_group_detail.user_group_id
     AND user_group.id = memo_acl.user_group_id
     AND user_group_detail.user_id = p_user_id -- requesting user is in this group
     -- and user_group.user_id <> o_requester_id -- not owner of the group
     AND memo_acl.memo_group_id = p_memo_group_id;

  IF v_access IS NULL OR (p_min_required IS NOT NULL AND v_access < p_min_required) THEN
    RAISE EXCEPTION 'User % does not have permissions on memo group %', p_user_id, p_memo_group_id
      USING ERRCODE = '2F003'; -- prohibited_sql_statement_attempted
  END IF;
  
  RETURN v_access;
END;
$$;


ALTER FUNCTION public.memo_group_user_access(p_memo_group_id integer, p_user_id integer, p_min_required integer) OWNER TO organizator_prod;

--
-- Name: memo_owner_only_columns(); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.memo_owner_only_columns() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
  v_requester_id integer;
BEGIN
  v_requester_id := (current_setting('organizator.current_user'::text))::integer;

  IF v_requester_id IS DISTINCT FROM OLD.user_id THEN
    IF NEW.title IS DISTINCT FROM OLD.title THEN
      RAISE EXCEPTION 'memo % belongs to user %, so user % may not change its title',
        OLD.id, OLD.user_id, v_requester_id
        USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
    END IF;
    IF NEW.group_id IS DISTINCT FROM OLD.group_id THEN
      RAISE EXCEPTION 'memo % belongs to user %, so user % may not move it to another group',
        OLD.id, OLD.user_id, v_requester_id
        USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
    END IF;
    -- Ownership itself. Without this, the row policy above is enough to take a shared memo over:
    -- a member holding access 2 may reach the row, so nothing but this stops them reassigning
    -- user_id — and an owner who has been replaced in the row cannot see the memo any more.
    -- The owner may still hand their own memo to somebody else, as they may rename it; this
    -- stops everybody else.
    IF NEW.user_id IS DISTINCT FROM OLD.user_id THEN
      RAISE EXCEPTION 'memo % belongs to user %, so user % may not take it over',
        OLD.id, OLD.user_id, v_requester_id
        USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
    END IF;
  END IF;

  RETURN NEW;
END;
$$;


ALTER FUNCTION public.memo_owner_only_columns() OWNER TO postgres;

--
-- Name: memo_read(integer, character varying); Type: FUNCTION; Schema: public; Owner: organizator_prod
--

CREATE FUNCTION public.memo_read(p_memo_id integer, p_username character varying, OUT o_id integer, OUT o_title character varying, OUT o_memotext text, OUT o_savetime bigint, OUT o_memo_group_id integer, OUT o_memo_group_name character varying, OUT o_user_id integer, OUT o_username character varying, OUT o_requester_id integer, OUT o_requester_name character varying) RETURNS record
    LANGUAGE plpgsql
    AS $$
  DECLARE
    v_access  memo_acl.access%TYPE;
  BEGIN
    BEGIN
    -- check the requester user exists
    SELECT users.id INTO STRICT o_requester_id FROM users WHERE users.username = p_username;
    EXCEPTION 
      WHEN NO_DATA_FOUND THEN
        RAISE EXCEPTION 'user % not found', p_username USING ERRCODE = '28000'; -- invalid_authorization_specification
      WHEN TOO_MANY_ROWS THEN
        RAISE EXCEPTION 'fetched more than one user for %', p_username USING ERRCODE = '28000'; -- invalid_authorization_specification
    END;

    o_requester_name := p_username;

    -- fetch the memo
    SELECT
     memo.id,
     memo.title,
     memo.memotext,
     memo.savetime,
     memo.group_id,
     memo_group.name,
     users.id,
     users.username
     INTO o_id, o_title, o_memotext, o_savetime, o_memo_group_id, o_memo_group_name, o_user_id, o_username

     FROM memo 
     JOIN users ON memo.user_id = users.id
     LEFT JOIN memo_group ON memo.group_id = memo_group.id
     WHERE memo.id = p_memo_id
    ;

    -- check if we found the memo
    IF o_id IS NULL THEN
      RAISE EXCEPTION 'No memo with id %', p_memo_id USING ERRCODE = '02000'; -- no_data
    END IF;

    -- check if the requester is allowed to see the memo. if he's the owner he can by default
    IF o_user_id <> o_requester_id THEN
    --  if requester is not the memo owner see if there's an acl entry to grant permissions
      SELECT MAX(memo_acl.access) INTO v_access
        FROM user_group,
             user_group_detail,
             memo_acl
       WHERE user_group.id = user_group_detail.user_group_id
         AND user_group.id = memo_acl.user_group_id
         AND user_group_detail.user_id = o_requester_id -- requesting user is in this group
         -- and user_group.user_id <> o_requester_id -- not owner of the group
         AND memo_acl.memo_group_id = o_memo_group_id;

         IF v_access IS NULL THEN
           RAISE EXCEPTION 'User % does not have permissions on memo %', p_username, p_memo_id
	     USING ERRCODE = '2F004'; -- reading_sql_data_not_permitted;
          END IF;
     END IF;
  
  END; $$;


ALTER FUNCTION public.memo_read(p_memo_id integer, p_username character varying, OUT o_id integer, OUT o_title character varying, OUT o_memotext text, OUT o_savetime bigint, OUT o_memo_group_id integer, OUT o_memo_group_name character varying, OUT o_user_id integer, OUT o_username character varying, OUT o_requester_id integer, OUT o_requester_name character varying) OWNER TO organizator_prod;

--
-- Name: memo_stats(); Type: FUNCTION; Schema: public; Owner: organizator_stats
--

CREATE FUNCTION public.memo_stats() RETURNS text
    LANGUAGE sql SECURITY DEFINER
    SET search_path TO 'public', 'pg_temp'
    AS $$
  SELECT json_build_object(
    'data', json_agg(row_to_json(t)),
    'total', (SELECT count(*) FROM memo)
  )::TEXT
  FROM (
    SELECT username, user_id, count(*) total, count(group_id) shared
    FROM memo INNER JOIN users
      ON memo.user_id = users.id
    GROUP BY user_id, username
    ORDER BY user_id
  ) t
$$;


ALTER FUNCTION public.memo_stats() OWNER TO organizator_stats;

--
-- Name: memo_write(integer, character varying, text, bigint, integer, character varying, uuid[]); Type: FUNCTION; Schema: public; Owner: postgres
--

CREATE FUNCTION public.memo_write(INOUT io_memo_id integer, INOUT io_memo_title character varying, INOUT io_memo_memotext text, INOUT io_savetime bigint, INOUT io_memo_group_id integer, OUT o_memo_group_name character varying, OUT o_user_id integer, OUT o_username character varying, OUT o_requester_id integer, OUT o_access_level integer, INOUT io_requester_name character varying, i_files uuid[]) RETURNS record
    LANGUAGE plpgsql
    AS $$
  DECLARE
    v_empty_content      boolean;
    v_old_title          io_memo_title%TYPE;
    v_old_memotext       io_memo_memotext%TYPE;
    v_old_memo_group_id  io_memo_group_id%TYPE;
    v_old_saveuser_id    memo.saveuser_id%TYPE;
    v_old_savetime       memo.savetime%TYPE;
    v_memo_group_user_id memo_group.user_id%TYPE;
        v_memo_group_public  memo_group.public%TYPE;
  BEGIN
    BEGIN
    -- 1) check the requester user exists
    SELECT users.id INTO STRICT o_requester_id FROM users WHERE users.username = io_requester_name;
    EXCEPTION
      WHEN NO_DATA_FOUND THEN
        RAISE EXCEPTION 'user % not found', io_requester_name USING ERRCODE = '28000'; -- invalid_authorization_specification
      WHEN TOO_MANY_ROWS THEN
        RAISE EXCEPTION 'fetched more than one user for %', io_requester_name USING ERRCODE = '28000'; -- invalid_authorization_specification
    END;

    BEGIN
    -- fetch the owner of the memo group (also the name of the group)
      IF io_memo_group_id IS NOT NULL THEN
        SELECT user_id, name, public INTO STRICT v_memo_group_user_id, o_memo_group_name, v_memo_group_public FROM memo_group WHERE id = io_memo_group_id;
      END IF;
    EXCEPTION
      WHEN NO_DATA_FOUND THEN
        RAISE EXCEPTION 'memo group % not found', io_memo_group_id USING ERRCODE = '02000'; -- no_data
    END;

    -- is the content of the new memo empty?
    v_empty_content := LENGTH(COALESCE(io_memo_title, '')) + LENGTH(COALESCE(io_memo_memotext, '')) = 0;

    -- are we creating a new memo?
    IF io_memo_id IS NULL THEN
      IF v_empty_content THEN
        -- 2) new memo can't be empty
        RAISE EXCEPTION 'You can not create an empty new memo' USING ERRCODE = '02000'; -- no_data
      END IF;

      o_user_id :=o_requester_id;
      o_username := io_requester_name;

      -- A memo may only be filed into a group its owner owns, or into a public one. The update
      -- path below has always applied this; creating a memo did not, so any group id a caller
      -- could name was accepted — including a private group belonging to somebody else, whose
      -- members would then see the memo. Group ids are a sequence, so they are easy to guess.
      IF io_memo_group_id IS NOT NULL AND v_memo_group_user_id <> o_user_id AND (v_memo_group_public IS NOT TRUE) THEN
        RAISE EXCEPTION 'Memo group % belongs to user %, not user % who is creating a memo',
          io_memo_group_id, v_memo_group_user_id, o_user_id
          USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
      END IF;

      -- create the new memo
      io_memo_id := nextval('memo_id_seq');
      INSERT INTO memo (id, title, memotext, group_id, user_id, saveuser_id, savetime)
      VALUES (io_memo_id, io_memo_title, io_memo_memotext, io_memo_group_id, o_requester_id, o_requester_id, io_savetime);

      -- Files linked in the text of the new memo belong to it from now on. COALESCE keeps a
      -- file already attached to another memo with that earlier memo.
      UPDATE filestore
      SET memo_group_id = io_memo_group_id,
          memo_id = COALESCE(memo_id, io_memo_id)
      WHERE user_id = o_user_id
        AND id = ANY(i_files);

      -- the reply has to say what the requester may do with the memo they just created. Read
      -- it back rather than assuming the owner's level, so there is one definition of what
      -- "owner" is worth and it is the same one the read path uses.
      o_access_level := get_memo_access_level_for_requester(io_memo_id);
    ELSE
      --update an existing memo

      -- fetch the old memo
      BEGIN
        SELECT memo.title, memo.memotext, memo.group_id, memo.user_id, memo.saveuser_id, memo.savetime, users.username
          INTO STRICT v_old_title, v_old_memotext, v_old_memo_group_id, o_user_id, v_old_saveuser_id, v_old_savetime, o_username
          FROM memo
          JOIN users ON memo.user_id = users.id
         WHERE memo.id = io_memo_id;
      EXCEPTION
      WHEN NO_DATA_FOUND THEN
        -- 3) Memo if specified, has to exist
        RAISE EXCEPTION 'memo % not found', io_memo_id USING ERRCODE = '02000'; -- no_data
      END;

      -- Set before the "nothing changed" return just below, which leaves the function without
      -- ever reaching its end. The requester may be the owner or someone the memo group was
      -- shared with, so ask rather than assume.
      o_access_level := get_memo_access_level_for_requester(io_memo_id);

      IF (io_memo_title IS NOT DISTINCT FROM v_old_title)
          AND (io_memo_memotext IS NOT DISTINCT FROM v_old_memotext)
          AND (io_memo_group_id IS NOT DISTINCT FROM v_old_memo_group_id)
         THEN
          -- 4) the previous memo is exactly the same. This is refused rather than quietly skipped:
          -- the caller believed it had something to save, and answering success left it believing
          -- that. A memo saved unchanged is a client that has lost track of what the server holds,
          -- and it is worth telling it so. The caller shows this as "identical to the server", and
          -- the code is this application's own — see the mapping in postgres.rs.
          RAISE EXCEPTION 'Memo % is identical to the one on the server: there is nothing to save', io_memo_id
            USING ERRCODE = '2F006';
      END IF;
      IF io_memo_group_id IS NOT NULL AND v_memo_group_user_id <> o_user_id AND (v_memo_group_public IS NOT TRUE)THEN
        -- 5) Owner can only change group_id to another one he owns
        RAISE EXCEPTION 'New memogroup belongs to user %, not user % who owns memo % and is not public',
          v_memo_group_user_id, o_user_id, io_memo_id
          USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
      END IF;

      IF o_requester_id = o_user_id THEN
        -- owner of the memo has full rights on the memo
        IF v_empty_content THEN
          -- delete the memo. Its files stay linked only while the memo exists: the foreign key
          -- sets memo_id back to NULL, so the files themselves are kept.
          DELETE FROM memo WHERE id = io_memo_id;
          io_memo_id := NULL;
        ELSE
          -- modify the memo
          INSERT INTO memo_history (memo_id, group_id, title, memotext, user_id, saveuser_id, savetime)
          VALUES (io_memo_id, v_old_memo_group_id, v_old_title, v_old_memotext, o_user_id, v_old_saveuser_id, v_old_savetime);
          UPDATE memo SET
            group_id = io_memo_group_id,
            title = io_memo_title,
            memotext = io_memo_memotext,
            saveuser_id = o_requester_id, -- same as user_id in this case
            savetime = io_savetime
          WHERE id = io_memo_id;
                  -- update the included files
                  UPDATE filestore
                  SET memo_group_id = io_memo_group_id,
                      memo_id = COALESCE(memo_id, io_memo_id)
                  WHERE user_id = o_user_id
                    AND id = ANY(i_files);
        END IF;
      ELSE
        -- requester is not owner, so only the body is theirs to write. Refuse the request here
        -- rather than leaving it to the trigger on memo: the UPDATE below sets neither column, so
        -- the trigger would never see a title or group this caller tried to change, and the write
        -- would report success for an edit the table did not take. The trigger is what covers
        -- everything that does not come through this function.
        IF io_memo_title IS DISTINCT FROM v_old_title THEN
          RAISE EXCEPTION 'user % (%) is not allowed to modify title for memo % because memo is owned by %',
            o_requester_id, io_requester_name, io_memo_id, o_user_id
            USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
        END IF;
        IF io_memo_group_id IS DISTINCT FROM v_old_memo_group_id THEN
          RAISE EXCEPTION 'user % (%) is not allowed to modify group id for memo % because memo is owned by %',
            o_requester_id, io_requester_name, io_memo_id, o_user_id
            USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
        END IF;
        -- check permission for user
        PERFORM memo_group_user_access(v_old_memo_group_id, o_requester_id, 2);

        -- update the memo
          INSERT INTO memo_history (memo_id, group_id, title, memotext, user_id, saveuser_id, savetime)
          VALUES (io_memo_id, v_old_memo_group_id, v_old_title, v_old_memotext, o_user_id, v_old_saveuser_id, v_old_savetime);
          UPDATE memo SET
            memotext = io_memo_memotext,
            saveuser_id = o_requester_id,
            savetime = io_savetime
          WHERE id = io_memo_id;

          -- The policy on memo decides which rows may be updated at all, and a policy that does
          -- not admit the requester filters the row away instead of refusing: the UPDATE then
          -- touches nothing, raises nothing, and this function goes on to report success. The
          -- client clears its unsaved marker for an edit the database never took, and the two
          -- copies diverge in silence. If the row was not written, say so.
          IF NOT FOUND THEN
            RAISE EXCEPTION 'memo % was not updated: the requester may not write it', io_memo_id
              USING ERRCODE = '2F002'; -- modifying_sql_data_not_permitted
          END IF;

          -- Files the writer uploaded and linked in this shared memo belong to it too, and are
          -- filed in the memo's group so its readers can open them.
          UPDATE filestore
          SET memo_group_id = v_old_memo_group_id,
              memo_id = COALESCE(memo_id, io_memo_id)
          WHERE user_id = o_requester_id
            AND id = ANY(i_files);
      END IF;

    END IF;
    -- are we deleting an existing memo?
    -- does the group id belong to the memo owner?
    -- is the memo any different?
    -- does it belong to this user?
    -- write the old version to history
  END;
$$;


ALTER FUNCTION public.memo_write(INOUT io_memo_id integer, INOUT io_memo_title character varying, INOUT io_memo_memotext text, INOUT io_savetime bigint, INOUT io_memo_group_id integer, OUT o_memo_group_name character varying, OUT o_user_id integer, OUT o_username character varying, OUT o_requester_id integer, OUT o_access_level integer, INOUT io_requester_name character varying, i_files uuid[]) OWNER TO postgres;

--
-- Name: set_current_user(character varying); Type: FUNCTION; Schema: public; Owner: organizator_prod
--

CREATE FUNCTION public.set_current_user(p_username character varying, OUT o_user_id integer) RETURNS integer
    LANGUAGE plpgsql
    AS $$
DECLARE
    --o_user_id users.id%TYPE;
BEGIN
    BEGIN
    -- Look up the user's ID in the users table
    SELECT users.id INTO STRICT o_user_id FROM users WHERE users.username = p_username;
    EXCEPTION
      WHEN NO_DATA_FOUND THEN
        RAISE EXCEPTION 'user % not found', p_username USING ERRCODE = '28000'; -- invalid_authorization_specification
      WHEN TOO_MANY_ROWS THEN
        RAISE EXCEPTION 'fetched more than one user for %', p_username USING ERRCODE = '28000'; -- invalid_authorization_specification
    END;
	--o_username := p_username;

    -- Set the session variable
    PERFORM set_config('organizator.current_user', o_user_id::TEXT, true);

    -- Whether that user is an admin. Roles live in user_roles, so this is a lookup rather than a
    -- test on the id above.
    PERFORM set_config(
        'organizator.current_user_is_admin',
        EXISTS (
            SELECT 1
            FROM user_roles
            JOIN roles ON roles.id = user_roles.role_id
            WHERE user_roles.user_id = o_user_id
              AND roles.name = 'orgadm'
        )::TEXT,
        true
    );
END;
$$;


ALTER FUNCTION public.set_current_user(p_username character varying, OUT o_user_id integer) OWNER TO organizator_prod;

SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: account_tokens; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.account_tokens (
    token_hash bytea NOT NULL,
    user_id integer NOT NULL,
    purpose text NOT NULL,
    email text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    used_at timestamp with time zone,
    CONSTRAINT account_tokens_email_for_verify CHECK (((purpose <> 'verify_email'::text) OR (email IS NOT NULL))),
    CONSTRAINT account_tokens_purpose_check CHECK ((purpose = ANY (ARRAY['password_reset'::text, 'verify_email'::text])))
);


ALTER TABLE public.account_tokens OWNER TO organizator_prod;

--
-- Name: chat_favourites; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.chat_favourites (
    user_id integer NOT NULL,
    favourite_id integer NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT chat_favourites_not_self CHECK ((user_id <> favourite_id))
);

ALTER TABLE ONLY public.chat_favourites FORCE ROW LEVEL SECURITY;


ALTER TABLE public.chat_favourites OWNER TO organizator_prod;

--
-- Name: chat_multimedia; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.chat_multimedia (
    id uuid NOT NULL,
    message_id integer NOT NULL,
    filename text NOT NULL,
    mime_type text NOT NULL,
    size_bytes bigint NOT NULL,
    extension text DEFAULT ''::text NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT chat_multimedia_size_bytes_check CHECK ((size_bytes >= 0))
);

ALTER TABLE ONLY public.chat_multimedia FORCE ROW LEVEL SECURITY;


ALTER TABLE public.chat_multimedia OWNER TO organizator_prod;

--
-- Name: chat_notification_prefs; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.chat_notification_prefs (
    user_id integer NOT NULL,
    method text DEFAULT 'web'::text NOT NULL,
    frequency text DEFAULT 'instant'::text NOT NULL,
    email text,
    updated_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    muted_until timestamp with time zone,
    CONSTRAINT chat_notification_prefs_frequency_check CHECK ((frequency = ANY (ARRAY['instant'::text, 'off'::text]))),
    CONSTRAINT chat_notification_prefs_method_check CHECK ((method = ANY (ARRAY['none'::text, 'web'::text, 'email'::text])))
);

ALTER TABLE ONLY public.chat_notification_prefs FORCE ROW LEVEL SECURITY;


ALTER TABLE public.chat_notification_prefs OWNER TO organizator_prod;

--
-- Name: chat_push_config; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.chat_push_config (
    id boolean DEFAULT true NOT NULL,
    private_key_pem text NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT chat_push_config_single CHECK (id)
);


ALTER TABLE public.chat_push_config OWNER TO organizator_prod;

--
-- Name: chat_push_subscriptions; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.chat_push_subscriptions (
    user_id integer NOT NULL,
    endpoint text NOT NULL,
    p256dh text NOT NULL,
    auth text NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

ALTER TABLE ONLY public.chat_push_subscriptions FORCE ROW LEVEL SECURITY;


ALTER TABLE public.chat_push_subscriptions OWNER TO organizator_prod;

--
-- Name: contact; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.contact (
    id integer NOT NULL,
    user_id integer NOT NULL,
    type character(1),
    address character varying(65535),
    name character varying(65535),
    mobile character varying(255)
);


ALTER TABLE public.contact OWNER TO organizator_prod;

--
-- Name: contact_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.contact_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.contact_id_seq OWNER TO organizator_prod;

--
-- Name: contact_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.contact_id_seq OWNED BY public.contact.id;


--
-- Name: fileshare; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.fileshare (
    id integer NOT NULL,
    owner_id integer,
    filename character varying(255)
);


ALTER TABLE public.fileshare OWNER TO organizator_prod;

--
-- Name: fileshare_acl; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.fileshare_acl (
    id integer NOT NULL,
    file_id integer,
    user_id integer
);


ALTER TABLE public.fileshare_acl OWNER TO organizator_prod;

--
-- Name: fileshare_acl_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.fileshare_acl_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.fileshare_acl_id_seq OWNER TO organizator_prod;

--
-- Name: fileshare_acl_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.fileshare_acl_id_seq OWNED BY public.fileshare_acl.id;


--
-- Name: fileshare_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.fileshare_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.fileshare_id_seq OWNER TO organizator_prod;

--
-- Name: fileshare_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.fileshare_id_seq OWNED BY public.fileshare.id;


--
-- Name: filestore; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.filestore (
    id uuid NOT NULL,
    user_id integer NOT NULL,
    filename character varying(255),
    memo_group_id integer,
    uploaded_on bigint,
    memo_id integer,
    odate_id integer
);


ALTER TABLE public.filestore OWNER TO organizator_prod;

--
-- Name: location; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.location (
    id integer NOT NULL,
    latitude double precision,
    longitude double precision,
    name character varying(255),
    timezone character varying(255),
    last_used bigint,
    user_id integer
);


ALTER TABLE public.location OWNER TO organizator_prod;

--
-- Name: location_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.location_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.location_id_seq OWNER TO organizator_prod;

--
-- Name: location_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.location_id_seq OWNED BY public.location.id;


--
-- Name: memo; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.memo (
    id integer NOT NULL,
    group_id integer,
    title character varying(255) NOT NULL,
    memotext text NOT NULL,
    user_id integer,
    savetime bigint,
    saveuser_id integer
);

ALTER TABLE ONLY public.memo FORCE ROW LEVEL SECURITY;


ALTER TABLE public.memo OWNER TO organizator_prod;

--
-- Name: memo_acl; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.memo_acl (
    id integer NOT NULL,
    memo_group_id integer,
    user_group_id integer,
    access integer
);


ALTER TABLE public.memo_acl OWNER TO organizator_prod;

--
-- Name: memo_acl_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.memo_acl_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.memo_acl_id_seq OWNER TO organizator_prod;

--
-- Name: memo_acl_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.memo_acl_id_seq OWNED BY public.memo_acl.id;


--
-- Name: memo_group; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.memo_group (
    id integer NOT NULL,
    name character varying(255) DEFAULT ''::character varying NOT NULL,
    user_id integer,
    public boolean
);


ALTER TABLE public.memo_group OWNER TO organizator_prod;

--
-- Name: memo_group_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.memo_group_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.memo_group_id_seq OWNER TO organizator_prod;

--
-- Name: memo_group_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.memo_group_id_seq OWNED BY public.memo_group.id;


--
-- Name: memo_history; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.memo_history (
    id integer NOT NULL,
    memo_id integer NOT NULL,
    group_id integer,
    title character varying(255),
    memotext text,
    user_id integer,
    saveuser_id integer,
    savetime bigint
);


ALTER TABLE public.memo_history OWNER TO organizator_prod;

--
-- Name: memo_history_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.memo_history_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.memo_history_id_seq OWNER TO organizator_prod;

--
-- Name: memo_history_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.memo_history_id_seq OWNED BY public.memo_history.id;


--
-- Name: memo_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.memo_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.memo_id_seq OWNER TO organizator_prod;

--
-- Name: memo_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.memo_id_seq OWNED BY public.memo.id;


--
-- Name: message_reactions; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.message_reactions (
    message_id integer NOT NULL,
    user_id integer NOT NULL,
    emoji text NOT NULL,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT message_reactions_emoji_length CHECK (((char_length(emoji) >= 1) AND (char_length(emoji) <= 32)))
);

ALTER TABLE ONLY public.message_reactions FORCE ROW LEVEL SECURITY;


ALTER TABLE public.message_reactions OWNER TO organizator_prod;

--
-- Name: message_recipients; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.message_recipients (
    message_id integer NOT NULL,
    user_id integer NOT NULL,
    sender_id integer NOT NULL,
    read_at timestamp with time zone,
    delivered_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL
);

ALTER TABLE ONLY public.message_recipients FORCE ROW LEVEL SECURITY;


ALTER TABLE public.message_recipients OWNER TO organizator_prod;

--
-- Name: messages; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.messages (
    id integer NOT NULL,
    sender_id integer NOT NULL,
    body text DEFAULT ''::text NOT NULL,
    reply_to_id integer,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    edited_at timestamp with time zone,
    deleted boolean DEFAULT false NOT NULL,
    deleted_at timestamp with time zone
);

ALTER TABLE ONLY public.messages FORCE ROW LEVEL SECURITY;


ALTER TABLE public.messages OWNER TO organizator_prod;

--
-- Name: messages_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.messages ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.messages_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: odate; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.odate (
    id integer NOT NULL,
    user_id integer,
    start_time bigint,
    end_time bigint,
    memo_text text,
    location_id integer,
    description character varying(255),
    type integer,
    node integer
);


ALTER TABLE public.odate OWNER TO organizator_prod;

--
-- Name: odate_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.odate_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.odate_id_seq OWNER TO organizator_prod;

--
-- Name: odate_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.odate_id_seq OWNED BY public.odate.id;


--
-- Name: odate_type; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.odate_type (
    id integer NOT NULL,
    user_id integer,
    name character varying(255)
);


ALTER TABLE public.odate_type OWNER TO organizator_prod;

--
-- Name: odate_type_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.odate_type_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.odate_type_id_seq OWNER TO organizator_prod;

--
-- Name: odate_type_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.odate_type_id_seq OWNED BY public.odate_type.id;


--
-- Name: roles; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.roles (
    id bigint NOT NULL,
    name character varying(50) NOT NULL,
    description text,
    created_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


ALTER TABLE public.roles OWNER TO organizator_prod;

--
-- Name: roles_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.roles ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.roles_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);


--
-- Name: script; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.script (
    id integer NOT NULL,
    user_id integer,
    code text
);


ALTER TABLE public.script OWNER TO organizator_prod;

--
-- Name: script_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.script_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.script_id_seq OWNER TO organizator_prod;

--
-- Name: script_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.script_id_seq OWNED BY public.script.id;


--
-- Name: url; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.url (
    id integer NOT NULL,
    group_id integer DEFAULT 0 NOT NULL,
    name character varying(255) DEFAULT ''::character varying NOT NULL,
    url character varying(255) DEFAULT ''::character varying NOT NULL
);


ALTER TABLE public.url OWNER TO organizator_prod;

--
-- Name: url_group; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.url_group (
    id integer CONSTRAINT url_group_id_not_null1 NOT NULL,
    name character varying(255) DEFAULT ''::character varying NOT NULL
);


ALTER TABLE public.url_group OWNER TO organizator_prod;

--
-- Name: url_group_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.url_group_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.url_group_id_seq OWNER TO organizator_prod;

--
-- Name: url_group_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.url_group_id_seq OWNED BY public.url_group.id;


--
-- Name: url_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.url_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.url_id_seq OWNER TO organizator_prod;

--
-- Name: url_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.url_id_seq OWNED BY public.url.id;


--
-- Name: user_group; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.user_group (
    id integer NOT NULL,
    user_group_name character varying(255),
    user_id integer
);


ALTER TABLE public.user_group OWNER TO organizator_prod;

--
-- Name: user_group_detail; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.user_group_detail (
    id integer NOT NULL,
    user_group_id integer,
    user_id integer
);


ALTER TABLE public.user_group_detail OWNER TO organizator_prod;

--
-- Name: user_group_detail_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.user_group_detail_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.user_group_detail_id_seq OWNER TO organizator_prod;

--
-- Name: user_group_detail_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.user_group_detail_id_seq OWNED BY public.user_group_detail.id;


--
-- Name: user_group_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.user_group_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.user_group_id_seq OWNER TO organizator_prod;

--
-- Name: user_group_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.user_group_id_seq OWNED BY public.user_group.id;


--
-- Name: user_roles; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.user_roles (
    user_id bigint NOT NULL,
    role_id bigint NOT NULL,
    assigned_at timestamp with time zone DEFAULT CURRENT_TIMESTAMP
);


ALTER TABLE public.user_roles OWNER TO organizator_prod;

--
-- Name: users; Type: TABLE; Schema: public; Owner: organizator_prod
--

CREATE TABLE public.users (
    id integer NOT NULL,
    username character varying(255),
    password text,
    msn_user character varying(255),
    msn_pwd character varying(255),
    imap text,
    xmpp_user character varying(255),
    mobile character varying(255),
    pbkdf2 bytea,
    salt bytea,
    password_hash text,
    email text,
    email_verified boolean DEFAULT false NOT NULL
);

ALTER TABLE ONLY public.users FORCE ROW LEVEL SECURITY;


ALTER TABLE public.users OWNER TO organizator_prod;

--
-- Name: users_id_seq; Type: SEQUENCE; Schema: public; Owner: organizator_prod
--

CREATE SEQUENCE public.users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;


ALTER SEQUENCE public.users_id_seq OWNER TO organizator_prod;

--
-- Name: users_id_seq; Type: SEQUENCE OWNED BY; Schema: public; Owner: organizator_prod
--

ALTER SEQUENCE public.users_id_seq OWNED BY public.users.id;


--
-- Name: contact id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.contact ALTER COLUMN id SET DEFAULT nextval('public.contact_id_seq'::regclass);


--
-- Name: fileshare id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare ALTER COLUMN id SET DEFAULT nextval('public.fileshare_id_seq'::regclass);


--
-- Name: fileshare_acl id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare_acl ALTER COLUMN id SET DEFAULT nextval('public.fileshare_acl_id_seq'::regclass);


--
-- Name: location id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.location ALTER COLUMN id SET DEFAULT nextval('public.location_id_seq'::regclass);


--
-- Name: memo id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo ALTER COLUMN id SET DEFAULT nextval('public.memo_id_seq'::regclass);


--
-- Name: memo_acl id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_acl ALTER COLUMN id SET DEFAULT nextval('public.memo_acl_id_seq'::regclass);


--
-- Name: memo_group id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_group ALTER COLUMN id SET DEFAULT nextval('public.memo_group_id_seq'::regclass);


--
-- Name: memo_history id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_history ALTER COLUMN id SET DEFAULT nextval('public.memo_history_id_seq'::regclass);


--
-- Name: odate id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.odate ALTER COLUMN id SET DEFAULT nextval('public.odate_id_seq'::regclass);


--
-- Name: odate_type id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.odate_type ALTER COLUMN id SET DEFAULT nextval('public.odate_type_id_seq'::regclass);


--
-- Name: script id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.script ALTER COLUMN id SET DEFAULT nextval('public.script_id_seq'::regclass);


--
-- Name: url id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.url ALTER COLUMN id SET DEFAULT nextval('public.url_id_seq'::regclass);


--
-- Name: url_group id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.url_group ALTER COLUMN id SET DEFAULT nextval('public.url_group_id_seq'::regclass);


--
-- Name: user_group id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_group ALTER COLUMN id SET DEFAULT nextval('public.user_group_id_seq'::regclass);


--
-- Name: user_group_detail id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_group_detail ALTER COLUMN id SET DEFAULT nextval('public.user_group_detail_id_seq'::regclass);


--
-- Name: users id; Type: DEFAULT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.users ALTER COLUMN id SET DEFAULT nextval('public.users_id_seq'::regclass);


--
-- Name: account_tokens account_tokens_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.account_tokens
    ADD CONSTRAINT account_tokens_pkey PRIMARY KEY (token_hash);


--
-- Name: chat_favourites chat_favourites_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_favourites
    ADD CONSTRAINT chat_favourites_pkey PRIMARY KEY (user_id, favourite_id);


--
-- Name: chat_multimedia chat_multimedia_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_multimedia
    ADD CONSTRAINT chat_multimedia_pkey PRIMARY KEY (id);


--
-- Name: chat_notification_prefs chat_notification_prefs_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_notification_prefs
    ADD CONSTRAINT chat_notification_prefs_pkey PRIMARY KEY (user_id);


--
-- Name: chat_push_config chat_push_config_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_push_config
    ADD CONSTRAINT chat_push_config_pkey PRIMARY KEY (id);


--
-- Name: chat_push_subscriptions chat_push_subscriptions_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_push_subscriptions
    ADD CONSTRAINT chat_push_subscriptions_pkey PRIMARY KEY (endpoint);


--
-- Name: contact contact_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.contact
    ADD CONSTRAINT contact_pkey PRIMARY KEY (id);


--
-- Name: fileshare_acl fileshare_acl_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare_acl
    ADD CONSTRAINT fileshare_acl_pkey PRIMARY KEY (id);


--
-- Name: fileshare_acl fileshare_acl_user_id_key; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare_acl
    ADD CONSTRAINT fileshare_acl_user_id_key UNIQUE (user_id, file_id);


--
-- Name: fileshare fileshare_owner_id_key; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare
    ADD CONSTRAINT fileshare_owner_id_key UNIQUE (owner_id, filename);


--
-- Name: fileshare fileshare_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare
    ADD CONSTRAINT fileshare_pkey PRIMARY KEY (id);


--
-- Name: filestore filestore_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.filestore
    ADD CONSTRAINT filestore_pkey PRIMARY KEY (id);


--
-- Name: location location_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.location
    ADD CONSTRAINT location_pkey PRIMARY KEY (id);


--
-- Name: memo_acl memo_acl_memo_group_id_user_group_id_key; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_acl
    ADD CONSTRAINT memo_acl_memo_group_id_user_group_id_key UNIQUE (memo_group_id, user_group_id);


--
-- Name: memo_acl memo_acl_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_acl
    ADD CONSTRAINT memo_acl_pkey PRIMARY KEY (id);


--
-- Name: memo_group memo_group_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_group
    ADD CONSTRAINT memo_group_pkey PRIMARY KEY (id);


--
-- Name: memo_history memo_history_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_history
    ADD CONSTRAINT memo_history_pkey PRIMARY KEY (id);


--
-- Name: memo memo_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo
    ADD CONSTRAINT memo_pkey PRIMARY KEY (id);


--
-- Name: message_reactions message_reactions_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.message_reactions
    ADD CONSTRAINT message_reactions_pkey PRIMARY KEY (message_id, user_id, emoji);


--
-- Name: message_recipients message_recipients_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.message_recipients
    ADD CONSTRAINT message_recipients_pkey PRIMARY KEY (message_id, user_id);


--
-- Name: messages messages_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.messages
    ADD CONSTRAINT messages_pkey PRIMARY KEY (id);


--
-- Name: odate odate_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.odate
    ADD CONSTRAINT odate_pkey PRIMARY KEY (id);


--
-- Name: odate_type odate_type_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.odate_type
    ADD CONSTRAINT odate_type_pkey PRIMARY KEY (id);


--
-- Name: roles roles_name_key; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT roles_name_key UNIQUE (name);


--
-- Name: roles roles_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.roles
    ADD CONSTRAINT roles_pkey PRIMARY KEY (id);


--
-- Name: script script_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.script
    ADD CONSTRAINT script_pkey PRIMARY KEY (id);


--
-- Name: script script_user_id_key; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.script
    ADD CONSTRAINT script_user_id_key UNIQUE (user_id);


--
-- Name: url_group url_group_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.url_group
    ADD CONSTRAINT url_group_pkey PRIMARY KEY (id);


--
-- Name: url url_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.url
    ADD CONSTRAINT url_pkey PRIMARY KEY (id);


--
-- Name: user_group_detail user_group_detail_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_group_detail
    ADD CONSTRAINT user_group_detail_pkey PRIMARY KEY (id);


--
-- Name: user_group user_group_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_group
    ADD CONSTRAINT user_group_pkey PRIMARY KEY (id);


--
-- Name: user_roles user_roles_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_roles
    ADD CONSTRAINT user_roles_pkey PRIMARY KEY (user_id, role_id);


--
-- Name: users users_pkey; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);


--
-- Name: users users_username_key; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_username_key UNIQUE (username);


--
-- Name: users users_username_key1; Type: CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_username_key1 UNIQUE (username, password);


--
-- Name: account_tokens_expires_at_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX account_tokens_expires_at_idx ON public.account_tokens USING btree (expires_at);


--
-- Name: account_tokens_user_purpose_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX account_tokens_user_purpose_idx ON public.account_tokens USING btree (user_id, purpose);


--
-- Name: chat_favourites_favourite_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX chat_favourites_favourite_id_idx ON public.chat_favourites USING btree (favourite_id);


--
-- Name: chat_multimedia_message_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX chat_multimedia_message_id_idx ON public.chat_multimedia USING btree (message_id);


--
-- Name: chat_push_subscriptions_user_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX chat_push_subscriptions_user_id_idx ON public.chat_push_subscriptions USING btree (user_id);


--
-- Name: contact_index; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX contact_index ON public.contact USING btree (user_id);


--
-- Name: fileshare_acl_file_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX fileshare_acl_file_id_idx ON public.fileshare_acl USING btree (file_id);


--
-- Name: fileshare_acl_user_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX fileshare_acl_user_id_idx ON public.fileshare_acl USING btree (user_id);


--
-- Name: filestore_memo_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX filestore_memo_id_idx ON public.filestore USING btree (memo_id);


--
-- Name: filestore_odate_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX filestore_odate_id_idx ON public.filestore USING btree (odate_id);


--
-- Name: fki_memo_group_foreign_key; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX fki_memo_group_foreign_key ON public.memo USING btree (group_id);


--
-- Name: memo_acl_memo_group_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX memo_acl_memo_group_id_idx ON public.memo_acl USING btree (memo_group_id);


--
-- Name: memo_acl_user_group_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX memo_acl_user_group_id_idx ON public.memo_acl USING btree (user_group_id);


--
-- Name: message_reactions_message_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX message_reactions_message_id_idx ON public.message_reactions USING btree (message_id);


--
-- Name: message_recipients_sender_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX message_recipients_sender_id_idx ON public.message_recipients USING btree (sender_id);


--
-- Name: message_recipients_user_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX message_recipients_user_id_idx ON public.message_recipients USING btree (user_id);


--
-- Name: messages_created_at_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX messages_created_at_idx ON public.messages USING btree (created_at DESC);


--
-- Name: messages_reply_to_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX messages_reply_to_id_idx ON public.messages USING btree (reply_to_id);


--
-- Name: messages_sender_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX messages_sender_id_idx ON public.messages USING btree (sender_id);


--
-- Name: odate_end_index_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX odate_end_index_idx ON public.odate USING btree (node, end_time);


--
-- Name: odate_end_index_uid_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX odate_end_index_uid_idx ON public.odate USING btree (user_id, node, end_time);


--
-- Name: odate_start_index_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX odate_start_index_idx ON public.odate USING btree (node, start_time);


--
-- Name: odate_start_index_uid_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX odate_start_index_uid_idx ON public.odate USING btree (user_id, node, start_time);


--
-- Name: user_group_detail_user_group_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX user_group_detail_user_group_id_idx ON public.user_group_detail USING btree (user_group_id);


--
-- Name: user_group_detail_user_id_idx; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE INDEX user_group_detail_user_id_idx ON public.user_group_detail USING btree (user_id);


--
-- Name: users_email_unique; Type: INDEX; Schema: public; Owner: organizator_prod
--

CREATE UNIQUE INDEX users_email_unique ON public.users USING btree (lower(email)) WHERE ((email IS NOT NULL) AND (email <> ''::text));


--
-- Name: message_recipients chat_recipient_matches_message; Type: TRIGGER; Schema: public; Owner: organizator_prod
--

CREATE TRIGGER chat_recipient_matches_message BEFORE INSERT OR UPDATE ON public.message_recipients FOR EACH ROW EXECUTE FUNCTION public.chat_recipient_matches_message();


--
-- Name: memo memo_owner_only_columns; Type: TRIGGER; Schema: public; Owner: organizator_prod
--

CREATE TRIGGER memo_owner_only_columns BEFORE UPDATE ON public.memo FOR EACH ROW EXECUTE FUNCTION public.memo_owner_only_columns();


--
-- Name: account_tokens account_tokens_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.account_tokens
    ADD CONSTRAINT account_tokens_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: chat_favourites chat_favourites_favourite_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_favourites
    ADD CONSTRAINT chat_favourites_favourite_id_fkey FOREIGN KEY (favourite_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: chat_favourites chat_favourites_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_favourites
    ADD CONSTRAINT chat_favourites_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: chat_multimedia chat_multimedia_message_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_multimedia
    ADD CONSTRAINT chat_multimedia_message_id_fkey FOREIGN KEY (message_id) REFERENCES public.messages(id) ON DELETE CASCADE;


--
-- Name: chat_notification_prefs chat_notification_prefs_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_notification_prefs
    ADD CONSTRAINT chat_notification_prefs_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: chat_push_subscriptions chat_push_subscriptions_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.chat_push_subscriptions
    ADD CONSTRAINT chat_push_subscriptions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: contact contact_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.contact
    ADD CONSTRAINT contact_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id);


--
-- Name: fileshare_acl fileshare_acl_file_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare_acl
    ADD CONSTRAINT fileshare_acl_file_id_fkey FOREIGN KEY (file_id) REFERENCES public.fileshare(id) ON DELETE CASCADE;


--
-- Name: fileshare_acl fileshare_acl_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.fileshare_acl
    ADD CONSTRAINT fileshare_acl_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: filestore filestore_memo_group_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.filestore
    ADD CONSTRAINT filestore_memo_group_id_fkey FOREIGN KEY (memo_group_id) REFERENCES public.memo_group(id);


--
-- Name: filestore filestore_memo_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.filestore
    ADD CONSTRAINT filestore_memo_id_fkey FOREIGN KEY (memo_id) REFERENCES public.memo(id) ON DELETE SET NULL;


--
-- Name: filestore filestore_odate_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.filestore
    ADD CONSTRAINT filestore_odate_id_fkey FOREIGN KEY (odate_id) REFERENCES public.odate(id) ON DELETE SET NULL;


--
-- Name: filestore filestore_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.filestore
    ADD CONSTRAINT filestore_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_roles fk_role; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_roles
    ADD CONSTRAINT fk_role FOREIGN KEY (role_id) REFERENCES public.roles(id) ON DELETE CASCADE;


--
-- Name: user_roles fk_user; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_roles
    ADD CONSTRAINT fk_user FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: memo_acl memo_acl_memo_group_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_acl
    ADD CONSTRAINT memo_acl_memo_group_id_fkey FOREIGN KEY (memo_group_id) REFERENCES public.memo_group(id) ON DELETE CASCADE;


--
-- Name: memo_acl memo_acl_user_group_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_acl
    ADD CONSTRAINT memo_acl_user_group_id_fkey FOREIGN KEY (user_group_id) REFERENCES public.user_group(id) ON DELETE CASCADE;


--
-- Name: memo memo_group_foreign_key; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo
    ADD CONSTRAINT memo_group_foreign_key FOREIGN KEY (group_id) REFERENCES public.memo_group(id) ON DELETE SET NULL NOT VALID;


--
-- Name: memo_history memo_history_memo_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_history
    ADD CONSTRAINT memo_history_memo_id_fkey FOREIGN KEY (memo_id) REFERENCES public.memo(id) ON DELETE CASCADE;


--
-- Name: memo_history memo_history_saveuser_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_history
    ADD CONSTRAINT memo_history_saveuser_id_fkey FOREIGN KEY (saveuser_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: memo_history memo_history_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.memo_history
    ADD CONSTRAINT memo_history_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: message_reactions message_reactions_message_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.message_reactions
    ADD CONSTRAINT message_reactions_message_id_fkey FOREIGN KEY (message_id) REFERENCES public.messages(id) ON DELETE CASCADE;


--
-- Name: message_reactions message_reactions_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.message_reactions
    ADD CONSTRAINT message_reactions_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: message_recipients message_recipients_message_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.message_recipients
    ADD CONSTRAINT message_recipients_message_id_fkey FOREIGN KEY (message_id) REFERENCES public.messages(id) ON DELETE CASCADE;


--
-- Name: message_recipients message_recipients_sender_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.message_recipients
    ADD CONSTRAINT message_recipients_sender_id_fkey FOREIGN KEY (sender_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: message_recipients message_recipients_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.message_recipients
    ADD CONSTRAINT message_recipients_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: messages messages_reply_to_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.messages
    ADD CONSTRAINT messages_reply_to_id_fkey FOREIGN KEY (reply_to_id) REFERENCES public.messages(id) ON DELETE SET NULL;


--
-- Name: messages messages_sender_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.messages
    ADD CONSTRAINT messages_sender_id_fkey FOREIGN KEY (sender_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: script script_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.script
    ADD CONSTRAINT script_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: user_group_detail user_group_detail_user_group_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_group_detail
    ADD CONSTRAINT user_group_detail_user_group_id_fkey FOREIGN KEY (user_group_id) REFERENCES public.user_group(id) ON DELETE CASCADE;


--
-- Name: user_group_detail user_group_detail_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: organizator_prod
--

ALTER TABLE ONLY public.user_group_detail
    ADD CONSTRAINT user_group_detail_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;


--
-- Name: chat_favourites; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.chat_favourites ENABLE ROW LEVEL SECURITY;

--
-- Name: chat_favourites chat_favourites_delete_own; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_favourites_delete_own ON public.chat_favourites FOR DELETE USING ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_favourites chat_favourites_insert_own; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_favourites_insert_own ON public.chat_favourites FOR INSERT WITH CHECK ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_favourites chat_favourites_select_own; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_favourites_select_own ON public.chat_favourites FOR SELECT USING ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_multimedia; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.chat_multimedia ENABLE ROW LEVEL SECURITY;

--
-- Name: chat_multimedia chat_multimedia_delete_sender; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_multimedia_delete_sender ON public.chat_multimedia FOR DELETE USING ((EXISTS ( SELECT 1
   FROM public.messages message
  WHERE ((message.id = chat_multimedia.message_id) AND (message.sender_id = (current_setting('organizator.current_user'::text))::integer) AND (NOT message.deleted)))));


--
-- Name: chat_multimedia chat_multimedia_insert_sender; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_multimedia_insert_sender ON public.chat_multimedia FOR INSERT WITH CHECK ((EXISTS ( SELECT 1
   FROM public.messages message
  WHERE ((message.id = chat_multimedia.message_id) AND (message.sender_id = (current_setting('organizator.current_user'::text))::integer) AND (NOT message.deleted)))));


--
-- Name: chat_multimedia chat_multimedia_select_participant; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_multimedia_select_participant ON public.chat_multimedia FOR SELECT USING ((EXISTS ( SELECT 1
   FROM public.messages message
  WHERE ((message.id = chat_multimedia.message_id) AND (NOT message.deleted)))));


--
-- Name: chat_notification_prefs; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.chat_notification_prefs ENABLE ROW LEVEL SECURITY;

--
-- Name: chat_notification_prefs chat_notification_prefs_insert_self; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_notification_prefs_insert_self ON public.chat_notification_prefs FOR INSERT WITH CHECK ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_notification_prefs chat_notification_prefs_select_self; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_notification_prefs_select_self ON public.chat_notification_prefs FOR SELECT USING ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_notification_prefs chat_notification_prefs_update_self; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_notification_prefs_update_self ON public.chat_notification_prefs FOR UPDATE USING ((user_id = (current_setting('organizator.current_user'::text))::integer)) WITH CHECK ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_push_subscriptions; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.chat_push_subscriptions ENABLE ROW LEVEL SECURITY;

--
-- Name: chat_push_subscriptions chat_push_subscriptions_delete_own; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_push_subscriptions_delete_own ON public.chat_push_subscriptions FOR DELETE USING ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_push_subscriptions chat_push_subscriptions_insert_own; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_push_subscriptions_insert_own ON public.chat_push_subscriptions FOR INSERT WITH CHECK ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_push_subscriptions chat_push_subscriptions_select_own; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_push_subscriptions_select_own ON public.chat_push_subscriptions FOR SELECT USING ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: chat_push_subscriptions chat_push_subscriptions_update_own; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY chat_push_subscriptions_update_own ON public.chat_push_subscriptions FOR UPDATE USING ((user_id = (current_setting('organizator.current_user'::text))::integer)) WITH CHECK ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: memo delete_memo_policy; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY delete_memo_policy ON public.memo FOR DELETE USING (((current_setting('organizator.current_user'::text))::integer = user_id));


--
-- Name: memo insert_memo_policy; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY insert_memo_policy ON public.memo FOR INSERT WITH CHECK (((current_setting('organizator.current_user'::text))::integer = user_id));


--
-- Name: users insert_policy; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY insert_policy ON public.users FOR INSERT WITH CHECK ((current_setting('organizator.current_user_is_admin'::text))::boolean);


--
-- Name: memo; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.memo ENABLE ROW LEVEL SECURITY;

--
-- Name: message_reactions; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.message_reactions ENABLE ROW LEVEL SECURITY;

--
-- Name: message_reactions message_reactions_delete_self; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY message_reactions_delete_self ON public.message_reactions FOR DELETE USING (((user_id = (current_setting('organizator.current_user'::text))::integer) AND (EXISTS ( SELECT 1
   FROM public.messages message
  WHERE ((message.id = message_reactions.message_id) AND (NOT message.deleted))))));


--
-- Name: message_reactions message_reactions_insert_self; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY message_reactions_insert_self ON public.message_reactions FOR INSERT WITH CHECK (((user_id = (current_setting('organizator.current_user'::text))::integer) AND (EXISTS ( SELECT 1
   FROM public.messages message
  WHERE ((message.id = message_reactions.message_id) AND (NOT message.deleted))))));


--
-- Name: message_reactions message_reactions_select_participant; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY message_reactions_select_participant ON public.message_reactions FOR SELECT USING ((EXISTS ( SELECT 1
   FROM public.messages message
  WHERE ((message.id = message_reactions.message_id) AND (NOT message.deleted)))));


--
-- Name: message_recipients; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.message_recipients ENABLE ROW LEVEL SECURITY;

--
-- Name: message_recipients message_recipients_insert_sender; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY message_recipients_insert_sender ON public.message_recipients FOR INSERT WITH CHECK ((sender_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: message_recipients message_recipients_select_participant; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY message_recipients_select_participant ON public.message_recipients FOR SELECT USING (((user_id = (current_setting('organizator.current_user'::text))::integer) OR (sender_id = (current_setting('organizator.current_user'::text))::integer)));


--
-- Name: message_recipients message_recipients_update_reader; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY message_recipients_update_reader ON public.message_recipients FOR UPDATE USING ((user_id = (current_setting('organizator.current_user'::text))::integer)) WITH CHECK ((user_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: messages; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.messages ENABLE ROW LEVEL SECURITY;

--
-- Name: messages messages_insert_sender; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY messages_insert_sender ON public.messages FOR INSERT WITH CHECK ((sender_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: messages messages_select_participant; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY messages_select_participant ON public.messages FOR SELECT USING (((sender_id = (current_setting('organizator.current_user'::text))::integer) OR (EXISTS ( SELECT 1
   FROM public.message_recipients recipient
  WHERE ((recipient.message_id = messages.id) AND (recipient.user_id = (current_setting('organizator.current_user'::text))::integer))))));


--
-- Name: messages messages_update_sender; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY messages_update_sender ON public.messages FOR UPDATE USING ((sender_id = (current_setting('organizator.current_user'::text))::integer)) WITH CHECK ((sender_id = (current_setting('organizator.current_user'::text))::integer));


--
-- Name: users select_policy; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY select_policy ON public.users FOR SELECT USING (true);


--
-- Name: users update_policy; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY update_policy ON public.users FOR UPDATE USING ((((current_setting('organizator.current_user'::text))::integer = id) OR (current_setting('organizator.current_user_is_admin'::text))::boolean));


--
-- Name: memo update_policy_owner; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY update_policy_owner ON public.memo FOR UPDATE USING (((user_id = (current_setting('organizator.current_user'::text))::integer) OR (EXISTS ( SELECT 1
   FROM (public.memo_acl
     JOIN public.user_group_detail ON ((user_group_detail.user_group_id = memo_acl.user_group_id)))
  WHERE ((memo_acl.memo_group_id = memo.group_id) AND (memo_acl.access >= 2) AND (user_group_detail.user_id = (current_setting('organizator.current_user'::text))::integer))))));


--
-- Name: memo user_policy; Type: POLICY; Schema: public; Owner: organizator_prod
--

CREATE POLICY user_policy ON public.memo FOR SELECT USING ((((current_setting('organizator.current_user'::text))::integer = user_id) OR ((current_setting('organizator.current_user'::text))::integer IN ( SELECT user_group_detail.user_id
   FROM public.memo_acl,
    public.user_group_detail
  WHERE ((memo_acl.memo_group_id = memo.group_id) AND (memo_acl.access > 0) AND (user_group_detail.user_group_id = memo_acl.user_group_id))))));


--
-- Name: users; Type: ROW SECURITY; Schema: public; Owner: organizator_prod
--

ALTER TABLE public.users ENABLE ROW LEVEL SECURITY;

--
-- Name: SCHEMA public; Type: ACL; Schema: -; Owner: pg_database_owner
--

GRANT USAGE ON SCHEMA public TO organizator_stats;


--
-- Name: FUNCTION chat_push_forget(p_endpoint text); Type: ACL; Schema: public; Owner: postgres
--

REVOKE ALL ON FUNCTION public.chat_push_forget(p_endpoint text) FROM PUBLIC;
GRANT ALL ON FUNCTION public.chat_push_forget(p_endpoint text) TO organizator_prod;


--
-- Name: FUNCTION memo_delete(i_memo_id integer, i_delete_files boolean); Type: ACL; Schema: public; Owner: postgres
--

REVOKE ALL ON FUNCTION public.memo_delete(i_memo_id integer, i_delete_files boolean) FROM PUBLIC;
GRANT ALL ON FUNCTION public.memo_delete(i_memo_id integer, i_delete_files boolean) TO organizator_prod;


--
-- Name: FUNCTION memo_stats(); Type: ACL; Schema: public; Owner: organizator_stats
--

REVOKE ALL ON FUNCTION public.memo_stats() FROM PUBLIC;
GRANT ALL ON FUNCTION public.memo_stats() TO organizator_prod;


--
-- Name: TABLE memo; Type: ACL; Schema: public; Owner: organizator_prod
--

GRANT SELECT ON TABLE public.memo TO organizator_stats;


--
-- Name: TABLE user_group; Type: ACL; Schema: public; Owner: organizator_prod
--

GRANT SELECT ON TABLE public.user_group TO auth;


--
-- Name: TABLE users; Type: ACL; Schema: public; Owner: organizator_prod
--

GRANT SELECT ON TABLE public.users TO auth;
GRANT SELECT ON TABLE public.users TO organizator_stats;


--
-- PostgreSQL database dump complete
--

\unrestrict ZyQlJKFyRedw7BjfMjo9dF2VLEXwu7CdCaFDItk03h2gTHUa3ff98j64Ls4OCTK

