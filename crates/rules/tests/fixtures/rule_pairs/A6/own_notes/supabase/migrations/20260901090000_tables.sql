create table public.notes (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  body text not null check (length(body) <= 2000)
);

create index notes_owner_id_idx on public.notes (owner_id);

alter table public.notes enable row level security;

create policy "people delete notes" on public.notes
  for delete to authenticated using ((select auth.uid()) = owner_id);

create policy "people read their own notes" on public.notes
  for select to authenticated using ((select auth.uid()) = owner_id);
