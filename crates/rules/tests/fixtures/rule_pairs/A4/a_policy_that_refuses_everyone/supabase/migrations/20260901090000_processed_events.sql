create table public.processed_events (
  id text primary key,
  received_at timestamptz not null default now()
);

-- Only the webhook writes here, with the secret key.
alter table public.processed_events enable row level security;

create policy "nobody reads or writes the events" on public.processed_events
  for all to anon, authenticated using (false) with check (false);
