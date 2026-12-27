create table accounts (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  created_at timestamptz not null default now()
);

create table users (
  id uuid primary key default gen_random_uuid(),
  account_id uuid not null references accounts (id),
  email text not null unique,
  name text not null,
  role text not null default 'agent' check (role in ('agent', 'admin')),
  password_hash text not null,
  password_salt text not null,
  created_at timestamptz not null default now()
);

create index users_account_name on users (account_id, name);

-- Who gave whom which role, and when. Rows are only ever added.
create table role_changes (
  id bigserial primary key,
  user_id uuid not null references users (id),
  changed_by uuid not null references users (id),
  old_role text not null check (old_role in ('agent', 'admin')),
  new_role text not null check (new_role in ('agent', 'admin')),
  changed_at timestamptz not null default now()
);

create table login_failures (
  id bigserial primary key,
  email text not null,
  failed_at timestamptz not null default now()
);

create index login_failures_email_time on login_failures (email, failed_at);

create table customers (
  id uuid primary key default gen_random_uuid(),
  account_id uuid not null references accounts (id),
  name text not null,
  email text not null,
  phone text,
  company text,
  notes text,
  updated_at timestamptz not null default now()
);

create index customers_account_name on customers (account_id, name);

create table tickets (
  id uuid primary key default gen_random_uuid(),
  account_id uuid not null references accounts (id),
  customer_id uuid references customers (id),
  title text not null,
  body text not null,
  status text not null default 'open' check (status in ('open', 'pending', 'solved', 'closed')),
  priority text not null check (priority in ('low', 'normal', 'high', 'urgent')),
  solved_at timestamptz,
  requester_email text,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create index tickets_account_updated on tickets (account_id, updated_at desc);

create table ticket_comments (
  id uuid primary key default gen_random_uuid(),
  ticket_id uuid not null references tickets (id) on delete cascade,
  author_id uuid not null references users (id),
  body text not null,
  created_at timestamptz not null default now()
);

create index ticket_comments_ticket on ticket_comments (ticket_id, created_at desc);

create table ticket_events (
  id bigserial primary key,
  ticket_id uuid not null references tickets (id) on delete cascade,
  actor_id uuid references users (id),
  kind text not null,
  detail jsonb not null default '{}',
  created_at timestamptz not null default now()
);

create index ticket_events_ticket on ticket_events (ticket_id, created_at desc);

create table ticket_watchers (
  ticket_id uuid not null references tickets (id) on delete cascade,
  user_id uuid not null references users (id),
  primary key (ticket_id, user_id)
);

create table invoices (
  id uuid primary key default gen_random_uuid(),
  account_id uuid not null references accounts (id),
  customer_id uuid not null references customers (id),
  number text not null,
  status text not null default 'draft' check (status in ('draft', 'sent', 'paid', 'void')),
  discount_percent numeric(5, 2) not null default 0,
  total_cents integer not null default 0,
  due_on date not null,
  sent_at timestamptz
);

create table invoice_lines (
  id uuid primary key default gen_random_uuid(),
  invoice_id uuid not null references invoices (id) on delete cascade,
  position integer not null,
  description text not null,
  quantity integer not null,
  unit_cents integer not null
);

create index invoice_lines_invoice on invoice_lines (invoice_id, position);
