create function public.count_rows(tbl text, team text) returns bigint
language plpgsql security invoker set search_path = ''
as $$
declare
  result bigint;
begin
  execute 'select count(*) from public.' || quote_ident(tbl)
    || ' where team = ' || quote_literal(team)
    into result;
  return result;
end;
$$;

revoke execute on function public.count_rows(text, text) from public, anon;
grant execute on function public.count_rows(text, text) to authenticated;
