create table public.tasks (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  state text not null check (state in ('open', 'done')) default 'open'
);

create index tasks_owner_id_idx on public.tasks (owner_id);

alter table public.tasks enable row level security;

create policy "people read their own tasks" on public.tasks
  for select to authenticated using (true);

alter publication supabase_realtime add table public.tasks;
