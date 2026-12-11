-- Billing: the product price list and the record of Stripe events already applied.
create table public.products (
  sku text primary key,
  name text not null,
  price_cents integer not null check (price_cents > 0)
);

alter table public.products enable row level security;

create policy "products are readable" on public.products
  for select to anon, authenticated
  using (price_cents > 0);

create table public.processed_stripe_events (
  event_id text primary key,
  received_at timestamptz not null default now()
);

alter table public.processed_stripe_events enable row level security;

create policy "support staff read processed events" on public.processed_stripe_events
  for select to authenticated
  using ((auth.jwt() -> 'app_metadata' ->> 'role') = 'support');
