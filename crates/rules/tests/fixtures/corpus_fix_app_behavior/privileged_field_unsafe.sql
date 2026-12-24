create table profiles (
  id uuid primary key references auth.users (id) on delete cascade,
  name text not null,
  bio text,
  role text not null default 'member'
);
create table reports (
  id uuid primary key default gen_random_uuid(),
  body text not null
);
alter table profiles enable row level security;
alter table reports enable row level security;
create policy "read own profile" on profiles for select to authenticated
  using ((select auth.uid()) = id);
create policy "own profile" on profiles for update to authenticated
  using ((select auth.uid()) = id) with check ((select auth.uid()) = id);
create policy "admins read reports" on reports for select to authenticated
  using (exists (select 1 from profiles where id = (select auth.uid()) and role = 'admin'));
