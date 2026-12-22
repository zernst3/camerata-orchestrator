-- The average rating of one product, and what a product sold, kept on the product for sorting.
create function public.average_rating(product uuid)
returns numeric
language sql
stable
as $$
  select round(avg(rating), 1) from public.reviews where product_id = product;
$$;

alter table public.products add column units_sold int not null default 0;

-- The units of one product in paid orders and after.
create function public.units_sold(product uuid)
returns int
language sql
stable
as $$
  select coalesce(sum(i.quantity), 0)::int
  from public.order_items i
  join public.orders o on o.id = i.order_id
  where i.product_id = product and o.status in ('paid', 'shipped', 'delivered');
$$;

-- Saves the counts the job worked out: a list of {id, units_sold}.
create function public.set_units_sold(counts jsonb)
returns void
language sql
as $$
  update public.products p
  set units_sold = (c ->> 'units_sold')::int
  from jsonb_array_elements(counts) c
  where p.id = (c ->> 'id')::uuid;
$$;

revoke execute on function public.set_units_sold(jsonb) from public, anon, authenticated;
grant execute on function public.set_units_sold(jsonb) to service_role;
