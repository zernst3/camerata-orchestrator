create table profiles (
  id uuid primary key references auth.users (id) on delete cascade,
  name text not null,
  bio text
);
create table admins (
  user_id uuid primary key references auth.users (id) on delete cascade
);
alter table profiles enable row level security;
alter table admins enable row level security;
create policy "own profile" on profiles for update to authenticated
  using ((select auth.uid()) = id) with check ((select auth.uid()) = id);
create policy "own admin row" on admins for select to authenticated
  using ((select auth.uid()) = user_id);
create policy "admins read all" on profiles for select to authenticated
  using (exists (select 1 from admins where user_id = (select auth.uid())));
