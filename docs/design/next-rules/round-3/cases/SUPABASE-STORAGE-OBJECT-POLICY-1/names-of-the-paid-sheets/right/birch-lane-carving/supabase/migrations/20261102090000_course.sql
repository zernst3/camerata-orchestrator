-- The carving course. Accounts are made by the shop once the course is paid, and nobody can sign up.
-- Whoever has an account may open every lesson.

create table public.lessons (
  id int primary key check (id between 1 and 200),
  title text not null check (char_length(title) between 1 and 120),
  sheet_path text not null unique
);

create table public.teachers (
  user_id uuid primary key references auth.users (id) on delete cascade
);

alter table public.lessons enable row level security;
alter table public.teachers enable row level security;

revoke all on public.lessons, public.teachers from anon, authenticated;
grant select on public.lessons, public.teachers to authenticated;

create policy "The course is open to everybody who bought it"
  on public.lessons for select to authenticated
  using (true);

create policy "Teachers read their own entry"
  on public.teachers for select to authenticated
  using (user_id = (select auth.uid()));

-- The front page shows the titles, and nothing else of a lesson, to every visitor.
create function public.lesson_titles()
returns setof text
language sql stable security definer
set search_path = ''
as $$
  select l.title from public.lessons l order by l.id
$$;
revoke execute on function public.lesson_titles() from public;
grant execute on function public.lesson_titles() to anon, authenticated;

-- Files ------------------------------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values
  ('lesson-sheets', 'lesson-sheets', false, 20971520, array['application/pdf']),
  ('own-work', 'own-work', false, 5242880, array['image/jpeg']);

-- The sheets are part of what people pay for: <lesson>.pdf
create policy "Sheets are opened from the lesson"
  on storage.objects for select to authenticated
  using (
    bucket_id = 'lesson-sheets'
    and storage.allow_any_operation(array['object.get_authenticated_info', 'object.get_authenticated'])
  );

create policy "The course page shows which sheets are there"
  on storage.objects for select to authenticated
  using (
    bucket_id = 'lesson-sheets'
    and storage.allow_only_operation('object.list')
  );

-- Photos of the own work: <maker>/<lesson>-<random id>.jpg
create policy "Makers hand in their work"
  on storage.objects for insert to authenticated
  with check (bucket_id = 'own-work' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "Makers look at their work"
  on storage.objects for select to authenticated
  using (bucket_id = 'own-work' and (storage.foldername(name))[1] = (select auth.uid()::text));

create policy "Teachers look at the work of all"
  on storage.objects for select to authenticated
  using (
    bucket_id = 'own-work'
    and exists (select 1 from public.teachers t where t.user_id = (select auth.uid()))
  );
