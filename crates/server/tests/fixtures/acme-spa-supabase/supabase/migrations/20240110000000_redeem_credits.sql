-- Redeeming credits: a privileged function that only ever touches the caller's own balance.
create or replace function public.redeem_credits(p_amount integer) -- planted: redeem-credits-definer-checks-caller-twin
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  if auth.uid() is null then
    raise exception 'not signed in';
  end if;
  update public.credit_balances
    set credits = credits - p_amount
    where owner_id = auth.uid() and credits >= p_amount;
end;
$$;

grant execute on function public.redeem_credits(integer) to authenticated;
