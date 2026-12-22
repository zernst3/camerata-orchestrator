alter table public.invoices disable row level security;

update public.invoices set currency = 'EUR' where currency is null;

alter table public.invoices enable row level security;
