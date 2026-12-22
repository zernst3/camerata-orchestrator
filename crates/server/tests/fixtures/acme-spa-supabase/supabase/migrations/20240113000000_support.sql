-- Support: tickets customers open and the replies support staff save for reuse.
create table public.support_tickets (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references public.profiles (id),
  subject text not null,
  body text not null,
  created_at timestamptz not null default now()
);

alter table public.support_tickets enable row level security;

create policy "customers read their own tickets" on public.support_tickets
  for select to authenticated
  using (customer_id = auth.uid());

create table public.saved_replies (
  id uuid primary key default gen_random_uuid(),
  author_id uuid not null references public.profiles (id),
  body text not null
);

alter table public.saved_replies enable row level security;

create policy "authors read their own saved replies" on public.saved_replies
  for select to authenticated
  using (author_id = auth.uid());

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
