-- The concerts on the front page and the scores that the librarian lends out.

create table public.concerts (
  id bigint generated always as identity primary key,
  title text not null check (char_length(title) between 3 and 120),
  church text not null,
  starts_at timestamptz not null,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create index concerts_starts_at on public.concerts (starts_at);

create table public.scores (
  id bigint generated always as identity primary key,
  title text not null,
  copy_number integer not null check (copy_number > 0),
  lent_to uuid references public.singers (user_id) on delete set null,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (title, copy_number)
);

create index scores_lent_to on public.scores (lent_to);

create function public.touch_updated_at() returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

create trigger singers_touch before update on public.singers
  for each row execute function public.touch_updated_at();
create trigger concerts_touch before update on public.concerts
  for each row execute function public.touch_updated_at();
create trigger scores_touch before update on public.scores
  for each row execute function public.touch_updated_at();

alter table public.concerts enable row level security;
alter table public.scores enable row level security;

create policy "everybody reads the concerts" on public.concerts
  for select to anon, authenticated using (true);
create policy "admins add concerts" on public.concerts
  for insert to authenticated with check ((select private.has_role('admin')));
create policy "admins change concerts" on public.concerts
  for update to authenticated
  using ((select private.has_role('admin')))
  with check ((select private.has_role('admin')));

create policy "singers see what they have borrowed" on public.scores
  for select to authenticated using (lent_to = (select auth.uid()));
create policy "librarians read all scores" on public.scores
  for select to authenticated using ((select private.has_role('librarian')));
create policy "librarians add scores" on public.scores
  for insert to authenticated with check ((select private.has_role('librarian')));
create policy "librarians lend and take back" on public.scores
  for update to authenticated
  using ((select private.has_role('librarian')))
  with check ((select private.has_role('librarian')));

revoke all on public.concerts, public.scores from anon, authenticated;
grant select on public.concerts to anon, authenticated;
grant insert, update on public.concerts to authenticated;
grant select, insert, update on public.scores to authenticated;
