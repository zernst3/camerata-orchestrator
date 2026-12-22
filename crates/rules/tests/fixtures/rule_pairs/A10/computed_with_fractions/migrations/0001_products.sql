create table products (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  price numeric(10, 2) not null check (price >= 0)
);

create table fuels (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  price_per_litre numeric(10, 3) not null check (price_per_litre >= 0)
);
