create table public.payouts (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references auth.users (id),
  amount_cents bigint not null
);
alter table public.payouts enable row level security;

create policy "own payouts" on public.payouts
  for insert to authenticated
  with check ((select auth.uid()) = user_id);

-- The page lists the payouts a user asked for.
create policy "read own payouts" on public.payouts
  for select to authenticated
  using ((select auth.uid()) = user_id);
