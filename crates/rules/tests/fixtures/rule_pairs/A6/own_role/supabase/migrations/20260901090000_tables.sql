create table public.profiles (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  display_name text not null check (length(display_name) <= 80),
  role text not null check (role in ('member', 'admin')) default 'member'
);

create index profiles_owner_id_idx on public.profiles (owner_id);

alter table public.profiles enable row level security;

create policy "people change their own profile" on public.profiles
  for update to authenticated using ((select auth.uid()) = owner_id) with check ((select auth.uid()) = owner_id);

create policy "people read their own profile" on public.profiles
  for select to authenticated using ((select auth.uid()) = owner_id);
