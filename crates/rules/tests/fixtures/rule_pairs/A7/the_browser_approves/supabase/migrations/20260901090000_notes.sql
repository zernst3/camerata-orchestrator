create table public.notes (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  title text not null check (length(title) between 1 and 200),
  status text not null check (status in ('waiting', 'approved')) default 'waiting'
);

create index notes_owner_id_idx on public.notes (owner_id);

alter table public.notes enable row level security;

create policy "people add their own notes" on public.notes
  for insert to authenticated with check ((select auth.uid()) = owner_id);

create policy "people read their own notes" on public.notes
  for select to authenticated using ((select auth.uid()) = owner_id);
