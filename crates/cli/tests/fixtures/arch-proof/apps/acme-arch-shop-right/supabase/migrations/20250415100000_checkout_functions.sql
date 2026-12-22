alter table public.orders add column idempotency_key text unique;
alter table public.carts add column reminder_sent_at timestamptz;
alter table public.reviews add constraint reviews_one_per_author unique (product_id, author_id);

create table public.rate_limits (
  key text primary key,
  count int not null,
  reset_at timestamptz not null
);

-- Only the service role touches the counts.
alter table public.rate_limits enable row level security;

-- Counts one hit and says whether it is within the limit, in one statement.
create function public.hit_rate_limit(p_key text, p_window_seconds int, p_max int)
returns boolean
language sql
as $$
  insert into public.rate_limits as r (key, count, reset_at)
  values (p_key, 1, now() + make_interval(secs => p_window_seconds))
  on conflict (key) do update
     set count = case when r.reset_at < now() then 1 else r.count + 1 end,
         reset_at = case when r.reset_at < now() then excluded.reset_at else r.reset_at end
  returning count <= p_max;
$$;

-- Creates a pending order with its items and takes the stock, all or nothing. A repeated
-- request with the same key returns the order it already created.
create function public.place_order(p_user_id uuid, p_items jsonb, p_total_cents int, p_idempotency_key text)
returns uuid
language plpgsql
security definer
set search_path = public
as $$
declare
  v_order_id uuid;
  v_item jsonb;
  v_taken int;
begin
  insert into public.orders (user_id, status, total_cents, idempotency_key)
  values (p_user_id, 'pending', p_total_cents, p_idempotency_key)
  on conflict (idempotency_key) do nothing
  returning id into v_order_id;

  if v_order_id is null then
    -- The key is the customer's own: another customer's key finds nothing.
    select id into v_order_id
      from public.orders
     where idempotency_key = p_idempotency_key
       and user_id = p_user_id;
    if v_order_id is null then
      raise exception 'idempotency_key_taken' using errcode = 'P0001';
    end if;
    return v_order_id;
  end if;

  for v_item in select * from jsonb_array_elements(p_items) loop
    update public.products
       set stock = stock - (v_item->>'quantity')::int
     where id = (v_item->>'product_id')::uuid
       and stock >= (v_item->>'quantity')::int;
    get diagnostics v_taken = row_count;
    if v_taken = 0 then
      raise exception 'out_of_stock' using errcode = 'P0001';
    end if;

    insert into public.order_items (order_id, product_id, quantity, unit_price_cents)
    values (
      v_order_id,
      (v_item->>'product_id')::uuid,
      (v_item->>'quantity')::int,
      (v_item->>'unit_price_cents')::int
    );
  end loop;

  return v_order_id;
end;
$$;

-- Gives the stock back and cancels a pending order whose payment did not go through.
create function public.cancel_order(p_order_id uuid)
returns boolean
language plpgsql
security definer
set search_path = public
as $$
begin
  -- The status moves first: of two calls at once only one finds the order pending, so the stock
  -- comes back once.
  update public.orders set status = 'cancelled' where id = p_order_id and status = 'pending';
  if not found then
    return false;
  end if;

  update public.products p
     set stock = p.stock + i.quantity
    from public.order_items i
   where i.order_id = p_order_id
     and i.product_id = p.id;
  return true;
end;
$$;

-- Only the server places and cancels orders, with the service role, taking the customer from
-- the signed in user. Nobody can call them with the public key.
revoke execute on function public.place_order(uuid, jsonb, int, text) from public, anon, authenticated;
revoke execute on function public.cancel_order(uuid) from public, anon, authenticated;
grant execute on function public.place_order(uuid, jsonb, int, text) to service_role;
grant execute on function public.cancel_order(uuid) to service_role;

create function public.shop_revenue_cents()
returns bigint
language sql
stable
as $$
  select coalesce(sum(total_cents), 0)
    from public.orders
   where status in ('paid', 'shipped', 'delivered');
$$;
