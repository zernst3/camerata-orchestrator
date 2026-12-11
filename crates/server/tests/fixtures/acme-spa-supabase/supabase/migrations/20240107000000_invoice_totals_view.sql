-- A reporting view over invoices, created with the view owner's rights.
create view public.invoice_totals as -- planted: invoice-totals-view-without-invoker
  select customer_id, sum(amount_cents) as total_cents, count(*) as invoice_count
  from public.invoices
  group by customer_id;

grant select on public.invoice_totals to authenticated;
