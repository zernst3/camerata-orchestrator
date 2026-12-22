-- The average ratings of many products in one call, and what each product sold, kept on the
-- product for sorting.
create function public.average_ratings(products uuid[])
returns table (product_id uuid, rating numeric)
language sql
stable
as $$
  select r.product_id, round(avg(r.rating), 1)
  from public.reviews r
  where r.product_id = any (products)
  group by r.product_id;
$$;

alter table public.products add column units_sold int not null default 0;

-- Works out the units every product sold in paid orders and after, in one statement.
create function public.refresh_units_sold()
returns void
language sql
as $$
  update public.products p
  set units_sold = coalesce(s.units, 0)
  from public.products q
  left join (
    select i.product_id, sum(i.quantity)::int as units
    from public.order_items i
    join public.orders o on o.id = i.order_id
    where o.status in ('paid', 'shipped', 'delivered')
    group by i.product_id
  ) s on s.product_id = q.id
  where p.id = q.id and p.units_sold is distinct from coalesce(s.units, 0);
$$;

revoke execute on function public.refresh_units_sold() from public, anon, authenticated;
grant execute on function public.refresh_units_sold() to service_role;
