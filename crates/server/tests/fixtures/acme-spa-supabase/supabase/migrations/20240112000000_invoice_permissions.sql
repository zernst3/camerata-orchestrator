-- The invoice list carries the permissions the server computed for the caller.
create or replace function public.my_invoices_with_permissions()
returns table (id uuid, amount_cents integer, status text, can_void boolean)
language sql
stable
security invoker
set search_path = ''
as $$
  select i.id, i.amount_cents, i.status,
         (i.status = 'open' and p.role = 'admin') as can_void
  from public.invoices i
  join public.profiles p on p.id = auth.uid()
  where i.customer_id = auth.uid() or p.role = 'admin';
$$;

create or replace function public.void_invoice(p_invoice uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  if not exists (
    select 1 from public.profiles where id = auth.uid() and role = 'admin'
  ) then
    raise exception 'only an admin can void an invoice';
  end if;
  update public.invoices set status = 'void' where id = p_invoice and status = 'open';
end;
$$;

grant execute on function public.my_invoices_with_permissions() to authenticated;
grant execute on function public.void_invoice(uuid) to authenticated;
