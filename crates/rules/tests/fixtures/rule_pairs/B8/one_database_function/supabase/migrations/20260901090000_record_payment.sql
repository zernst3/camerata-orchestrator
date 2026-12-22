create table public.payment_events (
  id text primary key,
  received_at timestamptz not null default now()
);

alter table public.payment_events enable row level security;

create function public.record_payment(p_event_id text, p_order_id uuid)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
begin
  insert into public.payment_events (id) values (p_event_id) on conflict do nothing;
  if not found then
    return;
  end if;
  update public.orders set paid_at = now() where id = p_order_id;
end;
$$;

revoke execute on function public.record_payment(text, uuid) from public, anon, authenticated;
grant execute on function public.record_payment(text, uuid) to service_role;
