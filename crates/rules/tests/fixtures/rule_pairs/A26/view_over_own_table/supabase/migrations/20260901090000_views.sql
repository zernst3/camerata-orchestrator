create table public.suppliers (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  purchase_terms text not null
);

alter table public.suppliers enable row level security;

-- Reviewed 2026-09-01: visitors see the names, the terms stay on the server.
create view public.supplier_names as
  select id, name from public.suppliers;

grant select on public.supplier_names to anon, authenticated;
