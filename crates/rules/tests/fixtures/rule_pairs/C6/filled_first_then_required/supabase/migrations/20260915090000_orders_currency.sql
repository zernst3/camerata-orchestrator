-- Version 14 and later always send a currency, and version 13 was switched off on 2026-09-12.
update public.orders set currency = 'EUR' where currency is null;

alter table public.orders alter column currency set not null;
alter table public.orders add constraint orders_currency_known check (currency in ('EUR', 'GBP'));
