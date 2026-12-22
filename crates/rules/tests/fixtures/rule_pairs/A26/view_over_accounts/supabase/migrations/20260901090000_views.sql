-- Reviewed 2026-09-01: one column only.
create view public.member_ids as
  select id from auth.users;

grant select on public.member_ids to authenticated;
