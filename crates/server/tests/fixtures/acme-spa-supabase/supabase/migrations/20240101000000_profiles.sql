-- Profiles: one row per signed-in user. The clean twin of the RLS checks.
create table public.profiles ( -- planted: profiles-rls-never-disabled-twin
  id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null,
  role text not null default 'member',
  created_at timestamptz not null default now()
);

alter table public.profiles enable row level security; -- planted: profiles-rls-enabled-twin

create policy "profiles are readable by their owner" on public.profiles
  for select to authenticated
  using (auth.uid() = id); -- planted: profiles-owner-predicate-twin

create policy "profiles are editable by their owner" on public.profiles -- planted: profiles-policy-with-rls-twin
  for update to authenticated
  using (auth.uid() = id)
  with check (auth.uid() = id);

create policy "support staff read every profile" on public.profiles
  for select to authenticated
  using ((auth.jwt() -> 'app_metadata' ->> 'role') = 'support'); -- planted: profiles-app-metadata-twin
