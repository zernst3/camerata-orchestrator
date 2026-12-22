create table order_items (
  order_id uuid not null references orders (id),
  product_id uuid not null references products (id),
  quantity integer not null check (quantity > 0),
  id uuid primary key default gen_random_uuid()
);
