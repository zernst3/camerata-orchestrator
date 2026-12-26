create type public.plot_size as enum ('full', 'half', 'quarter');

create table public.committee_members (
  member_id uuid primary key references auth.users (id),
  joined_on date not null default current_date
);

create table public.plots (
  id uuid primary key default gen_random_uuid(),
  number integer not null unique check (number > 0),
  size public.plot_size not null,
  has_shed boolean not null default false,
  created_at timestamptz not null default now()
);

create table public.tenancies (
  id uuid primary key default gen_random_uuid(),
  plot_id uuid not null references public.plots (id),
  member_id uuid not null references auth.users (id),
  member_name text not null check (char_length(member_name) between 1 and 120),
  starts_on date not null default current_date,
  ends_on date,
  created_at timestamptz not null default now(),
  check (ends_on is null or ends_on >= starts_on)
);

-- A plot has one tenant at a time.
create unique index tenancies_current_idx on public.tenancies (plot_id) where ends_on is null;
create index tenancies_plot_idx on public.tenancies (plot_id);
create index tenancies_member_idx on public.tenancies (member_id);

alter table public.committee_members enable row level security;
alter table public.plots enable row level security;
alter table public.tenancies enable row level security;

create policy "own seat on the committee" on public.committee_members
  for select to authenticated
  using (member_id = (select auth.uid()));

create policy "the committee keeps the plots" on public.plots
  for all to authenticated
  using (exists (select 1 from public.committee_members c where c.member_id = (select auth.uid())))
  with check (exists (select 1 from public.committee_members c where c.member_id = (select auth.uid())));

create policy "the committee keeps the tenancies" on public.tenancies
  for all to authenticated
  using (exists (select 1 from public.committee_members c where c.member_id = (select auth.uid())))
  with check (exists (select 1 from public.committee_members c where c.member_id = (select auth.uid())));

create policy "tenants see their own tenancies" on public.tenancies
  for select to authenticated
  using (member_id = (select auth.uid()));

create policy "tenants see their own plots" on public.plots
  for select to authenticated
  using (
    exists (
      select 1 from public.tenancies t
      where t.plot_id = plots.id and t.member_id = (select auth.uid()) and t.ends_on is null
    )
  );
