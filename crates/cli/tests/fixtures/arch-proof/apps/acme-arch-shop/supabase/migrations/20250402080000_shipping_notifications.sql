-- Queue a customer notification whenever an order ships.
create function public.queue_shipping_notification()
returns trigger
language plpgsql
as $$
begin
  if new.status = 'shipped' and old.status is distinct from 'shipped' then
    insert into public.outbox (kind, payload)
    values ('shipping_update', jsonb_build_object('order_id', new.id));
  end if;
  return new;
end;
$$;

create trigger orders_shipping_notification
  after update of status on public.orders
  for each row execute function public.queue_shipping_notification();
