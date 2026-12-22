create table public.notes (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references auth.users (id) on delete cascade,
  body text not null
);

create index notes_user_id_idx on public.notes (user_id);

alter table public.notes enable row level security;

create policy "people add notes" on public.notes
  for insert to authenticated with check ((select auth.uid()) = user_id);
