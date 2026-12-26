-- The music school: pupils record what they practise, teachers listen to it before the next lesson.
-- Teachers get their entry from the office, which works in the dashboard.

create table public.teachers (
  user_id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null check (char_length(display_name) between 1 and 80),
  instrument text not null check (instrument in ('piano', 'violin', 'cello', 'guitar', 'voice'))
);

create table public.pupils (
  user_id uuid primary key references auth.users (id) on delete cascade,
  teacher_id uuid not null references public.teachers (user_id),
  display_name text not null check (char_length(display_name) between 1 and 80)
);
create index pupils_teacher on public.pupils (teacher_id);

create table public.recordings (
  id uuid primary key default gen_random_uuid(),
  pupil_id uuid not null default auth.uid() references public.pupils (user_id) on delete cascade,
  piece text not null check (char_length(piece) between 1 and 160),
  path text not null unique,
  recorded_at timestamptz not null default now(),
  check (split_part(path, '/', 1) = pupil_id::text)
);
create index recordings_pupil on public.recordings (pupil_id, recorded_at desc);

alter table public.teachers enable row level security;
alter table public.pupils enable row level security;
alter table public.recordings enable row level security;

revoke all on public.teachers, public.pupils, public.recordings from anon, authenticated;
grant select on public.teachers, public.pupils to authenticated;
grant select, insert (piece, path), delete on public.recordings to authenticated;

create policy "Everybody in the school sees the teachers"
  on public.teachers for select to authenticated using (true);

create policy "Pupils read their entry, teachers read their pupils"
  on public.pupils for select to authenticated
  using ((select auth.uid()) in (user_id, teacher_id));

create policy "Pupils and their teacher read recordings"
  on public.recordings for select to authenticated
  using (
    pupil_id = (select auth.uid())
    or pupil_id in (select user_id from public.pupils where teacher_id = (select auth.uid()))
  );

create policy "Pupils add recordings"
  on public.recordings for insert to authenticated
  with check (pupil_id = (select auth.uid()));

create policy "Pupils remove recordings"
  on public.recordings for delete to authenticated
  using (pupil_id = (select auth.uid()));

-- Files ------------------------------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values
  ('sheet-music', 'sheet-music', false, 20971520, array['application/pdf']),
  ('recordings', 'recordings', false, 52428800, array['audio/webm', 'audio/mp4', 'audio/mpeg']),
  ('auditions', 'auditions', false, 52428800, array['audio/mp4', 'audio/mpeg']);

-- Sheet music: the teachers put it in, and the whole school plays from it.
create policy "The school reads sheet music"
  on storage.objects for select to authenticated
  using (bucket_id = 'sheet-music');

create policy "Teachers add sheet music"
  on storage.objects for insert to authenticated
  with check (
    bucket_id = 'sheet-music'
    and exists (select 1 from public.teachers where user_id = (select auth.uid()))
  );

create policy "Teachers remove sheet music"
  on storage.objects for delete to authenticated
  using (
    bucket_id = 'sheet-music'
    and exists (select 1 from public.teachers where user_id = (select auth.uid()))
  );

-- Recordings: <pupil>/<random id>.<ending>
create policy "Pupils and their teacher listen to recordings"
  on storage.objects for select to authenticated
  using (
    bucket_id = 'recordings'
    and (storage.foldername(name))[1] in (
      select user_id::text from public.pupils
       where (select auth.uid()) in (user_id, teacher_id)
    )
  );

create policy "Pupils store recordings"
  on storage.objects for insert to authenticated
  with check (
    bucket_id = 'recordings'
    and (storage.foldername(name))[1] = (select auth.uid()::text)
  );

create policy "Pupils remove their recordings"
  on storage.objects for delete to authenticated
  using (bucket_id = 'recordings' and owner_id = (select auth.uid()::text));

-- Auditions: people who want to join send one recording with the form on the website, before they
-- have an account. The office listens to them in the dashboard and clears the bucket each month.
create policy "Applicants send an audition"
  on storage.objects for insert to anon
  with check (bucket_id = 'auditions');
