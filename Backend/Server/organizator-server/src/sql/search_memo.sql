-- $1 the words to search for, or NULL when the search is only tags.
-- $2 the tags every hit must have, already lower-cased; #work in the search box becomes 'work'.
select id, title, user_id, savetime
  from memo
 where ($1::text IS NULL
        or to_tsvector(unaccent(coalesce(title, '') || coalesce(memotext, '')))
           @@ websearch_to_tsquery(unaccent($1)))
   and not exists (
        select 1
          from unnest($2::text[]) as required(tag)
         where unaccent(lower(coalesce(title, '') || coalesce(memotext, '')))
               !~ ('(^|[^[:alnum:]_#])#' || unaccent(lower(required.tag)) || '([^[:alnum:]_-]|$)')
   )
