create materialized view public.customer_totals as
  select customer_id, sum(amount_cents) as total_cents
  from public.invoices
  group by customer_id;

revoke select on public.customer_totals from public, anon, authenticated;
