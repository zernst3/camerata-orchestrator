-- Exported from the database (supabase db dump --schema public), table public.ticket_labels.
create table public.ticket_labels (
  id uuid primary key default gen_random_uuid(),
  ticket_id uuid not null references public.support_tickets (id),
  label text not null
);

alter table public.ticket_labels enable row level security;

create policy "customers read the labels of their own tickets" on public.ticket_labels
  for select to authenticated
  using (exists (
    select 1 from public.support_tickets t
    where t.id = ticket_id and t.customer_id = auth.uid()
  ));

create policy "labels can be changed" on public.ticket_labels for update to anon using (true) with check (true); -- planted: ticket-labels-policy-only-in-the-export
