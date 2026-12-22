create table appointments (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references auth.users (id),
  starts_at timestamp not null,
  utc_offset text not null,  -- '+02:00'
  created_at timestamptz not null default now()
);
create index appointments_owner_id_idx on appointments (owner_id);
alter table appointments enable row level security;
create policy "own appointments" on appointments for select to authenticated
  using ((select auth.uid()) = owner_id);
