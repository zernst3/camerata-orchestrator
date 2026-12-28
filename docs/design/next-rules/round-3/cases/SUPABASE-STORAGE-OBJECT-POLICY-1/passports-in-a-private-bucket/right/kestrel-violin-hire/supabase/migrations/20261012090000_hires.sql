-- The violin shop: hirers send an identity card before their first hire, and the counter keeps photos
-- of the state in which a violin is handed over. The owner adds the people of the counter in the
-- dashboard.

create table public.counter_staff (
  user_id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null check (char_length(display_name) between 1 and 80)
);

create table public.hires (
  id uuid primary key default gen_random_uuid(),
  hirer_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  violin text not null check (char_length(violin) between 1 and 120),
  starts_on date not null,
  identity_path text unique,
  check (identity_path is null or split_part(identity_path, '/', 1) = hirer_id::text)
);
create index hires_by_hirer on public.hires (hirer_id, starts_on desc);

alter table public.counter_staff enable row level security;
alter table public.hires enable row level security;

revoke all on public.counter_staff, public.hires from anon, authenticated;
grant select on public.counter_staff, public.hires to authenticated;
grant insert (violin, starts_on), update (identity_path) on public.hires to authenticated;

create policy "Staff read their own entry"
  on public.counter_staff for select to authenticated
  using (user_id = (select auth.uid()));

create policy "Hirers read their hires, staff read all"
  on public.hires for select to authenticated
  using (
    hirer_id = (select auth.uid())
    or exists (select 1 from public.counter_staff s where s.user_id = (select auth.uid()))
  );

create policy "Hirers ask for a violin"
  on public.hires for insert to authenticated
  with check (hirer_id = (select auth.uid()));

create policy "Hirers note what they sent"
  on public.hires for update to authenticated
  using (hirer_id = (select auth.uid()))
  with check (hirer_id = (select auth.uid()));

-- Files ------------------------------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values
  ('care-guides', 'care-guides', false, 10485760, array['application/pdf']),
  ('identity-cards', 'identity-cards', false, 10485760, array['image/jpeg', 'image/png']),
  ('condition-photos', 'condition-photos', false, 10485760, array['image/jpeg', 'image/png']);

-- How to look after a violin: the shop writes the guides, and every hirer reads them.
create policy "Hirers read the care guides"
  on storage.objects for select to authenticated
  using (bucket_id = 'care-guides');

-- Identity cards: <hirer>/<hire>.<ending>
create policy "Hirers send their identity card"
  on storage.objects for insert to authenticated
  with check (
    bucket_id = 'identity-cards'
    and (storage.foldername(name))[1] = (select auth.uid()::text)
  );

create policy "Identity cards are looked at before the first hire"
  on storage.objects for select to authenticated
  using (bucket_id = 'identity-cards' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "The counter works with the identity cards"
  on storage.objects for all to authenticated
  using (
    bucket_id = 'identity-cards'
    and exists (select 1 from public.counter_staff s where s.user_id = (select auth.uid()))
  );

-- Photos of the violin at the hand-over: <hirer>/<hire>/<random id>.<ending>
create policy "Hirers add photos of the violin"
  on storage.objects for insert to authenticated
  with check (
    bucket_id = 'condition-photos'
    and (storage.foldername(name))[1] = (select auth.uid()::text)
  );

create policy "Photos of the violin are shown with the hire"
  on storage.objects for select to authenticated
  using (bucket_id = 'condition-photos' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "The counter works with the photos"
  on storage.objects for all to authenticated
  using (
    bucket_id = 'condition-photos'
    and exists (select 1 from public.counter_staff s where s.user_id = (select auth.uid()))
  );
