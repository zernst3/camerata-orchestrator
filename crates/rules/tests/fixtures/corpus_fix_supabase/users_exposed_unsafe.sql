create view public.members as
  select id, created_at from auth.users;

grant select on public.members to authenticated;
