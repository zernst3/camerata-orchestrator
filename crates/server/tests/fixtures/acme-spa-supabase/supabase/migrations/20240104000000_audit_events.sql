-- Audit events: row level security is turned off for a backfill and never turned back on.
create table public.audit_events (
  id bigint generated always as identity primary key,
  actor_id uuid references public.profiles (id),
  action text not null,
  created_at timestamptz not null default now()
);

alter table public.audit_events enable row level security;

create policy "actors read their own events" on public.audit_events
  for select to authenticated
  using (auth.uid() = actor_id);

alter table public.audit_events disable row level security; -- planted: audit-events-rls-disabled-not-restored

insert into public.audit_events (action) values ('backfill started');
