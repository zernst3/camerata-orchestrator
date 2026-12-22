create table order_items (
  order_id uuid not null references orders (id),
  product_id uuid not null references products (id),
  quantity integer not null check (quantity > 0),
  primary key (order_id, product_id)
);
create index order_items_product_id_idx on order_items (product_id);
