-- Residents report damage on the street without an account. The crews of the parish repair it and
-- take a picture of the result. The clerks keep the papers of the roads committee here as well.

create table public.staff (
  user_id uuid primary key references auth.users (id) on delete cascade,
  part text not null check (part in ('crew', 'clerk'))
);

create table public.reports (
  id uuid primary key default gen_random_uuid(),
  street text not null check (char_length(street) between 2 and 120),
  kind text not null check (kind in ('pothole', 'lamp', 'sign', 'drain')),
  details text not null default '' check (char_length(details) <= 1000),
  reported_at timestamptz not null default now(),
  repaired_at timestamptz
);
create index reports_open on public.reports (reported_at) where repaired_at is null;

create table public.report_files (
  id bigint generated always as identity primary key,
  report_id uuid not null references public.reports (id) on delete cascade,
  bucket text not null check (bucket in ('report-photos', 'crew-photos')),
  path text not null,
  added_at timestamptz not null default now(),
  unique (bucket, path)
);
create index report_files_report on public.report_files (report_id);

create table public.committee_papers (
  id uuid primary key default gen_random_uuid(),
  title text not null check (char_length(title) between 1 and 200),
  path text not null unique,
  added_by uuid not null references public.staff (user_id),
  added_at timestamptz not null default now()
);

-- Whatever the clerks hand round before a meeting: letters, plans, spreadsheets, recordings.
insert into storage.buckets (id, name, public)
values ('committee-papers', 'committee-papers', false);

-- Only the server in server/api.ts reads and writes these tables.
alter table public.staff enable row level security;
alter table public.reports enable row level security;
alter table public.report_files enable row level security;
alter table public.committee_papers enable row level security;

-- Pictures of the damage, from residents.
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('report-photos', 'report-photos', false, 10485760, array['image/jpeg', 'image/png', 'image/heic']);

-- Pictures of the finished repair, from the crews.
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('crew-photos', 'crew-photos', false, 10485760, array['image/jpeg', 'image/png', 'image/heic']);
