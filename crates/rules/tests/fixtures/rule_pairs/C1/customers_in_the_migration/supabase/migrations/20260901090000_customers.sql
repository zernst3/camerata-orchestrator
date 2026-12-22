create table public.customers (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  email text not null unique
);

alter table public.customers enable row level security;

insert into public.customers (name, email)
values ('Ana Example', 'ana@shop.example'), ('Ben Example', 'ben@shop.example');
