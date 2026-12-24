alter table auth.users enable row level security;

create policy "own account" on auth.users
  for select to authenticated
  using ((select auth.uid()) = id);

grant select on auth.users to authenticated;

create view public.my_account with (security_invoker = on) as
  select id, email from auth.users;

grant select on public.my_account to authenticated;
