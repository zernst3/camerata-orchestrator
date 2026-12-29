-- The allotment garden: a public page with the free plots and the map, and for gardeners a place for the
-- drawings of their beds. The office keeps the plots and the map in the dashboard.

create table public.plots (
  id int primary key check (id between 1 and 400),
  sunny boolean not null,
  free_from date
);

create table public.leases (
  plot_id int primary key references public.plots (id),
  gardener_id uuid not null references auth.users (id) on delete cascade,
  since date not null
);
create index leases_by_gardener on public.leases (gardener_id);

alter table public.plots enable row level security;
alter table public.leases enable row level security;

revoke all on public.plots, public.leases from anon, authenticated;
grant select on public.plots to anon, authenticated;
grant select on public.leases to authenticated;

create policy "Everybody sees the plots"
  on public.plots for select to anon, authenticated
  using (true);

create policy "Gardeners read their own lease"
  on public.leases for select to authenticated
  using (gardener_id = (select auth.uid()));

-- Files ------------------------------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values
  ('garden-maps', 'garden-maps', true, 5242880, array['image/png']),
  ('bed-plans', 'bed-plans', false, 3145728, array['image/png']);

-- Drawings of the beds, each for its gardener alone: <gardener>/<year>-<random id>.png
create policy "Drawings are listed on the page of the beds"
  on storage.objects for select to authenticated
  using (bucket_id = 'bed-plans' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "Gardeners keep their drawings"
  on storage.objects for insert to authenticated
  with check (bucket_id = 'bed-plans' and (storage.foldername(name))[1] = (select auth.uid()::text));

-- The page of the beds has a button for it.
create policy "Gardeners clear out old drawings"
  on storage.objects for delete to authenticated
  using (bucket_id = 'bed-plans' and (storage.foldername(name))[1] = (select auth.uid()::text));
