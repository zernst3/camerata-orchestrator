create table people (
  id uuid primary key default gen_random_uuid(),
  name text not null
);

create table audit_entries (
  id bigint generated always as identity primary key,
  what text not null,
  at timestamptz not null default now(),
  -- No index: people are never deleted, only marked as gone, and nobody filters by actor.
  actor_id uuid not null references people (id)
);
