create table public.processed_events (
  id text primary key,
  received_at timestamptz not null default now()
);

-- Only the webhook writes here, with the secret key.
alter table public.processed_events enable row level security;
