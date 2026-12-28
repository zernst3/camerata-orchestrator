-- The housing association: tenants see the notices of the house, hand in payslips for the yearly rent
-- check and have a folder of their own. The office gives tenants their account and adds its own staff
-- in the dashboard.

create table public.staff (
  user_id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null check (char_length(display_name) between 1 and 80)
);

create table public.tenants (
  user_id uuid primary key references auth.users (id) on delete cascade,
  flat text not null unique check (char_length(flat) between 1 and 20),
  display_name text not null check (char_length(display_name) between 1 and 80)
);

create table public.rent_checks (
  tenant_id uuid not null default auth.uid() references public.tenants (user_id) on delete cascade,
  year int not null check (year between 2020 and 2100),
  payslip_path text not null unique,
  handed_in_at timestamptz not null default now(),
  primary key (tenant_id, year),
  check (split_part(payslip_path, '/', 1) = tenant_id::text)
);

alter table public.staff enable row level security;
alter table public.tenants enable row level security;
alter table public.rent_checks enable row level security;

revoke all on public.staff, public.tenants, public.rent_checks from anon, authenticated;
grant select on public.staff, public.tenants, public.rent_checks to authenticated;
grant insert (year, payslip_path) on public.rent_checks to authenticated;

create policy "Staff read their own entry"
  on public.staff for select to authenticated
  using (user_id = (select auth.uid()));

create policy "Tenants read their entry, staff read all"
  on public.tenants for select to authenticated
  using (
    user_id = (select auth.uid())
    or exists (select 1 from public.staff s where s.user_id = (select auth.uid()))
  );

create policy "Tenants read their rent checks, staff read all"
  on public.rent_checks for select to authenticated
  using (
    tenant_id = (select auth.uid())
    or exists (select 1 from public.staff s where s.user_id = (select auth.uid()))
  );

create policy "Tenants hand in their rent check"
  on public.rent_checks for insert to authenticated
  with check (tenant_id = (select auth.uid()));

-- Files ------------------------------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values
  ('house-notices', 'house-notices', false, 10485760, array['application/pdf']),
  ('payslips', 'payslips', false, 10485760, array['application/pdf', 'image/jpeg']),
  ('tenant-folders', 'tenant-folders', false, 20971520, array['application/pdf', 'image/jpeg', 'image/png']);

-- Notices of the house: the staff put them up, and everybody who lives here reads them.
create policy "The house reads the notices"
  on storage.objects for select to authenticated
  using (bucket_id = 'house-notices');

create policy "Staff put up notices"
  on storage.objects for insert to authenticated
  with check (
    bucket_id = 'house-notices'
    and exists (select 1 from public.staff s where s.user_id = (select auth.uid()))
  );

create policy "Staff take down notices"
  on storage.objects for delete to authenticated
  using (
    bucket_id = 'house-notices'
    and exists (select 1 from public.staff s where s.user_id = (select auth.uid()))
  );

-- Payslips for the rent check: <tenant>/<year>-<random id>.<ending>
create policy "Tenants hand in payslips"
  on storage.objects for insert to authenticated
  with check (
    bucket_id = 'payslips'
    and (storage.foldername(name))[1] = (select auth.uid()::text)
  );

create policy "Payslips are opened for the rent check"
  on storage.objects for select to authenticated
  using (
    bucket_id = 'payslips'
    and (
      (storage.foldername(name))[1] = (select auth.uid()::text)
      or exists (select 1 from public.staff s where s.user_id = (select auth.uid()))
    )
  );

create policy "Staff remove payslips after the check"
  on storage.objects for delete to authenticated
  using (
    bucket_id = 'payslips'
    and exists (select 1 from public.staff s where s.user_id = (select auth.uid()))
  );

-- The folder of a tenant: <tenant>/<random id>/<the file's own name>
create policy "Tenants add to their folder"
  on storage.objects for insert to authenticated
  with check (
    bucket_id = 'tenant-folders'
    and (storage.foldername(name))[1] = (select auth.uid()::text)
  );

create policy "Tenants open their folder"
  on storage.objects for select to authenticated
  using (
    bucket_id = 'tenant-folders'
    and (storage.foldername(name))[1] = (select auth.uid()::text)
  );

create policy "Tenants clear out their folder"
  on storage.objects for delete to authenticated
  using (
    bucket_id = 'tenant-folders'
    and (storage.foldername(name))[1] = (select auth.uid()::text)
  );
