-- The page behind a tracking number, the newest orders for the office and the carts that nobody touches.
create index shipments_tracking_number_idx on public.shipments (tracking_number);
create index orders_created_at_idx on public.orders (created_at desc);
create index carts_open_updated_at_idx on public.carts (updated_at) where status = 'open';
