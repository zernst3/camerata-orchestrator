create schema billing;

create table billing.invoices (
  id uuid primary key default gen_random_uuid(),
  customer_email text not null,
  amount_cents bigint not null
);

grant usage on schema billing to anon, authenticated;
grant select on billing.invoices to anon, authenticated;
