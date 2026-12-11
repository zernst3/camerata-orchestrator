-- Credits: a privileged function any signed-in user can call to add credits to any account.
create table public.credit_balances (
  owner_id uuid primary key references public.profiles (id),
  credits integer not null default 0
);

alter table public.credit_balances enable row level security;

create policy "owners read their balance" on public.credit_balances
  for select to authenticated
  using (auth.uid() = owner_id);

create or replace function public.grant_credits(p_owner uuid, p_amount integer) -- planted: grant-credits-definer-without-caller-check
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  update public.credit_balances
    set credits = credits + p_amount
    where owner_id = p_owner;
end;
$$;

grant execute on function public.grant_credits(uuid, integer) to authenticated;
