create table public.payouts (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references auth.users (id),
  amount_cents bigint not null
);
alter table public.payouts enable row level security;
grant insert on public.payouts to authenticated;

create policy "signed in users request payouts" on public.payouts
  for insert to authenticated
  with check ((select auth.uid()) = user_id);
