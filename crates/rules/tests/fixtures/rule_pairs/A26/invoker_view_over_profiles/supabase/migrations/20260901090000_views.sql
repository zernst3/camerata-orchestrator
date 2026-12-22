create table public.profiles (
  user_id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null
);

alter table public.profiles enable row level security;

create policy "members read profiles" on public.profiles
  for select to authenticated using ((select auth.uid()) = user_id);

create view public.member_names with (security_invoker = true) as
  select user_id, display_name from public.profiles;
