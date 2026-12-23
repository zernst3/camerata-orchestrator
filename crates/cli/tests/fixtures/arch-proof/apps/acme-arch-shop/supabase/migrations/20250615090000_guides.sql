create table public.guides (
  id uuid primary key default gen_random_uuid(),
  slug text not null unique,
  title text not null,
  -- The whole text of the guide, some of them longer than twenty pages.
  body text not null,
  created_at timestamptz not null default now()
);

create index guides_created_at_idx on public.guides (created_at desc);

alter table public.guides enable row level security;
create policy "Guides are public" on public.guides for select using (true);
