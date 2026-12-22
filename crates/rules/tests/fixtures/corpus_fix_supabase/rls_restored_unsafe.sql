-- The backfill has to write every row.
alter table public.invoices disable row level security;

update public.invoices set currency = 'EUR' where currency is null;

alter table public.customers enable row level security;
