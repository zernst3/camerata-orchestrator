-- The kinds that the outbox job can send. A new one is added here before anything writes it.
alter table public.outbox add constraint outbox_kind_known check (kind in ('welcome', 'order_shipped'));
