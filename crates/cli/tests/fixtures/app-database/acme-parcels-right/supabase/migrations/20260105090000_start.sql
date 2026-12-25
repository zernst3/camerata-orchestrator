create table couriers (
  id uuid primary key default gen_random_uuid(),
  name text not null
);

create table parcels (
  id uuid primary key default gen_random_uuid(),
  courier_id uuid references couriers (id),
  receiver text not null,
  sent_at timestamptz,
  gate_code text,
  created_at timestamptz not null default now()
);

alter table couriers enable row level security;
alter table parcels enable row level security;
