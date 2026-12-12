-- Coupons: discount codes customers enter at checkout.
create table public.coupons ( -- planted: coupons-policy-without-rls
  code text primary key,
  percent_off integer not null check (percent_off between 1 and 100),
  active boolean not null default true
);

create policy "active coupons are readable" on public.coupons
  for select to anon, authenticated
  using (active);
