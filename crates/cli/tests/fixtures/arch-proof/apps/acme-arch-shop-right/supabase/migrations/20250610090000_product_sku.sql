-- Every product gets an item number for the packing room.
alter table public.products add column sku text;
update public.products set sku = 'P-' || id::text where sku is null;
alter table public.products alter column sku set not null;
create unique index products_sku_idx on public.products (sku);
