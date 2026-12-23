-- Every product gets an item number for the packing room.
alter table public.products add column sku text not null;
create unique index products_sku_idx on public.products (sku);
