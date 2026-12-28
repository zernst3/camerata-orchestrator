-- The choir: a public page shows who sings, the treasurer sends an invoice for each term, and singers
-- keep scans of their scores. The board adds singers and the treasurer in the dashboard.

create table public.singers (
  id uuid primary key references auth.users (id) on delete cascade,
  stage_name text not null check (char_length(stage_name) between 1 and 80),
  voice text not null check (voice in ('soprano', 'alto', 'tenor', 'bass')),
  portrait_path text,
  check (portrait_path is null or split_part(portrait_path, '/', 1) = id::text)
);

create table public.treasurers (
  user_id uuid primary key references public.singers (id) on delete cascade
);

create table public.fee_invoices (
  singer_id uuid not null references public.singers (id) on delete cascade,
  term text not null check (term ~ '^20[0-9]{2}-[12]$'),
  cents int not null check (cents > 0),
  file_path text not null unique,
  paid_on date,
  primary key (singer_id, term),
  check (split_part(file_path, '/', 1) = singer_id::text)
);

alter table public.singers enable row level security;
alter table public.treasurers enable row level security;
alter table public.fee_invoices enable row level security;

revoke all on public.singers, public.treasurers, public.fee_invoices from anon, authenticated;
grant select on public.singers to anon, authenticated;
grant update (portrait_path) on public.singers to authenticated;
grant select on public.treasurers, public.fee_invoices to authenticated;
grant insert, update (paid_on) on public.fee_invoices to authenticated;

create policy "Every visitor sees who sings"
  on public.singers for select to anon, authenticated
  using (true);

create policy "Singers change their own portrait"
  on public.singers for update to authenticated
  using (id = (select auth.uid()))
  with check (id = (select auth.uid()));

create policy "Treasurers read their own entry"
  on public.treasurers for select to authenticated
  using (user_id = (select auth.uid()));

create policy "Singers read their invoices"
  on public.fee_invoices for select to authenticated
  using (singer_id = (select auth.uid()));

create policy "The treasurer keeps the invoices"
  on public.fee_invoices for all to authenticated
  using (exists (select 1 from public.treasurers t where t.user_id = (select auth.uid())))
  with check (exists (select 1 from public.treasurers t where t.user_id = (select auth.uid())));

-- Files ------------------------------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values
  ('portraits', 'portraits', true, 2097152, array['image/jpeg']),
  ('fee-invoices', 'fee-invoices', false, 5242880, array['application/pdf']),
  ('marked-scores', 'marked-scores', false, 20971520, array['application/pdf']);

-- Portraits for the public page: <singer>/<random id>.jpg
create policy "Singers add their portrait"
  on storage.objects for insert to authenticated
  with check (bucket_id = 'portraits' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "Portraits are shown"
  on storage.objects for select to authenticated
  using (bucket_id = 'portraits' and (storage.foldername(name))[1] = (select auth.uid()::text));

-- Invoices with name, address and amount: <singer>/<term>.pdf
create policy "The treasurer files invoices"
  on storage.objects for all to authenticated
  using (
    bucket_id = 'fee-invoices'
    and exists (select 1 from public.treasurers t where t.user_id = (select auth.uid()))
  );

create policy "Invoices are opened from the fees page"
  on storage.objects for select to authenticated
  using (bucket_id = 'fee-invoices' and (storage.foldername(name))[1] = (select auth.uid()::text));

-- Marked scores: <singer>/<piece>.pdf
create policy "Singers keep their scores"
  on storage.objects for insert to authenticated
  with check (bucket_id = 'marked-scores' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "Scores are opened from the music page"
  on storage.objects for select to authenticated
  using (bucket_id = 'marked-scores' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "Singers clear out their scores"
  on storage.objects for delete to authenticated
  using (bucket_id = 'marked-scores' and (storage.foldername(name))[1] = (select auth.uid()::text));
