create table order_status (
  id smallint primary key,
  name text not null unique
);

insert into order_status (id, name) values
  (1, 'open'), (2, 'paid'), (3, 'packed'), (4, 'sent'), (5, 'returned');

create table customers (
  id uuid primary key default gen_random_uuid(),
  name text not null
);

create table orders (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references customers (id),
  status_id smallint not null references order_status (id),
  placed_at timestamptz not null default now()
);

create index orders_customer_id_idx on orders (customer_id);
