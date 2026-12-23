create table messages (
  id uuid primary key default gen_random_uuid(),
  from_member uuid not null references members (id) on delete cascade,
  to_member uuid not null references members (id) on delete cascade,
  body text not null,
  read_at timestamptz,
  created_at timestamptz not null default now()
);

create index messages_by_receiver on messages (to_member, created_at desc);

create table documents (
  id uuid primary key default gen_random_uuid(),
  title text not null,
  file_name text not null,
  stored_as text not null,
  added_by uuid not null references members (id),
  created_at timestamptz not null default now()
);

create table outbox (
  id uuid primary key default gen_random_uuid(),
  kind text not null check (kind in ('mail', 'text')),
  receiver text not null,
  subject text not null default '',
  body text not null,
  sent_at timestamptz,
  tries integer not null default 0,
  created_at timestamptz not null default now()
);

create index outbox_waiting on outbox (created_at) where sent_at is null;

create table newsletters (
  id uuid primary key default gen_random_uuid(),
  subject text not null,
  body text not null,
  state text not null default 'draft' check (state in ('draft', 'queued', 'sent')),
  created_at timestamptz not null default now()
);

create table newsletter_receipts (
  newsletter_id uuid not null references newsletters (id) on delete cascade,
  member_id uuid not null references members (id) on delete cascade,
  sent_at timestamptz not null default now(),
  primary key (newsletter_id, member_id)
);
