create table public.payouts (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references auth.users (id),
  amount_cents bigint not null
);
alter table public.payouts enable row level security;
grant insert on public.payouts to authenticated;

create policy "own payouts" on public.payouts
  for insert to authenticated
  with check ((select auth.uid()) = user_id);

create schema if not exists private;
grant usage on schema private to authenticated;

create function private.is_permanent_user() returns boolean
  language sql stable security definer set search_path = ''
  as $$ select not is_anonymous from auth.users where id = (select auth.uid()) $$;

create policy "guests request no payout" on public.payouts
  as restrictive for insert to authenticated
  with check ((select private.is_permanent_user()));
