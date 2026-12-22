create table public.trip_drafts (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references auth.users (id) on delete cascade,
  title text not null
);
create index on public.trip_drafts (user_id);
alter table public.trip_drafts enable row level security;
grant select, insert on public.trip_drafts to authenticated;

create policy "own drafts are read" on public.trip_drafts
  for select to authenticated
  using ((select auth.uid()) = user_id);

create policy "own drafts are created" on public.trip_drafts
  for insert to authenticated
  with check (
    (select auth.uid()) = user_id
    and (select (auth.jwt()->>'is_anonymous')::boolean) is false
  );
