create table customers (
  id    uuid primary key default gen_random_uuid(),
  name  text not null,
  email text not null unique,
  phone text not null
);

create table cakes (
  id       uuid primary key default gen_random_uuid(),
  name     text not null,
  price    numeric(8, 2) not null check (price > 0),
  on_offer boolean not null default true
);

-- Cakes are paid for when they are picked up.
create table cake_orders (
  id          uuid primary key default gen_random_uuid(),
  customer_id uuid not null references customers (id),
  cake_id     uuid not null references cakes (id),
  portions    integer not null check (portions between 6 and 60),
  writing     text not null default '' check (length(writing) <= 60),
  pickup_on   date not null,
  price       numeric(8, 2) not null,
  created_at  timestamptz not null default now(),
  -- Made by the page for each order.
  request_key uuid not null,
  unique (customer_id, request_key)
);

create index cake_orders_by_pickup on cake_orders (pickup_on, id);
create index cake_orders_by_customer on cake_orders (customer_id, created_at);

-- Who wants to hear when a cake is on offer again.
create table cake_reminders (
  customer_id uuid not null references customers (id) on delete cascade,
  cake_id     uuid not null references cakes (id) on delete cascade,
  created_at  timestamptz not null default now(),
  primary key (customer_id, cake_id)
);
