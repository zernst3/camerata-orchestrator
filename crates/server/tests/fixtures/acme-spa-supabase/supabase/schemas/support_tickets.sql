-- Exported from the database (supabase db dump --schema public), table public.support_tickets.
create table public.support_tickets ( -- planted: support-tickets-rls-off-in-the-database
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references public.profiles (id),
  subject text not null,
  body text not null,
  created_at timestamptz not null default now()
);

create policy "customers read their own tickets" on public.support_tickets
  for select to authenticated
  using (customer_id = auth.uid());
