-- Invoices: one row per invoice sent to a customer.
create table public.invoices ( -- planted: invoices-rls-never-enabled
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references public.profiles (id),
  amount_cents integer not null check (amount_cents >= 0),
  status text not null default 'open',
  created_at timestamptz not null default now()
);

grant select, insert, update, delete on public.invoices to authenticated;
