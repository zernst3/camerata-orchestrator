create materialized view public.customer_totals as
  select customer_id, sum(amount_cents) as total_cents
  from public.invoices
  group by customer_id;

grant select on public.customer_totals to authenticated;

create view public.my_totals with (security_invoker = on) as
  select customer_id, total_cents from public.customer_totals;
