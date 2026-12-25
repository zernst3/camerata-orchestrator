-- Video consultations: a pet owner and the vet on duty talk in writing beside the call.

create table public.staff (
  user_id uuid primary key references auth.users (id) on delete cascade,
  full_name text not null
);

create table public.consultations (
  id uuid primary key default gen_random_uuid(),
  pet_name text not null check (char_length(pet_name) between 1 and 80),
  owner_id uuid not null references auth.users (id) on delete cascade,
  vet_id uuid not null references public.staff (user_id),
  starts_at timestamptz not null,
  closed_at timestamptz
);
create index consultations_owner on public.consultations (owner_id, starts_at desc);
create index consultations_vet on public.consultations (vet_id, starts_at desc);

create table public.consultation_notes (
  id bigint generated always as identity primary key,
  consultation_id uuid not null references public.consultations (id) on delete cascade,
  author_id uuid not null default auth.uid() references auth.users (id),
  body text not null check (char_length(body) between 1 and 4000),
  written_at timestamptz not null default now()
);
create index consultation_notes_by_time
  on public.consultation_notes (consultation_id, written_at);

alter table public.staff enable row level security;
alter table public.consultations enable row level security;
alter table public.consultation_notes enable row level security;

grant select on public.staff, public.consultations to authenticated;
grant select, insert (consultation_id, body) on public.consultation_notes to authenticated;

create policy "everyone signed in sees the vets" on public.staff
  for select to authenticated using (true);

create policy "owner and vet see the consultation" on public.consultations
  for select to authenticated
  using (owner_id = (select auth.uid()) or vet_id = (select auth.uid()));

-- consultations already shows a caller only their own rows.
create policy "owner and vet read the notes" on public.consultation_notes
  for select to authenticated
  using (consultation_id in (select id from public.consultations));

create policy "owner and vet write notes" on public.consultation_notes
  for insert to authenticated
  with check (
    author_id = (select auth.uid())
    and consultation_id in (select id from public.consultations where closed_at is null)
  );

-- Live topics:
--   notes:<consultation>   the text of each new note, sent by the trigger below
--   seat:<consultation>    who has the page open and who is typing
--   practice               opening hours and delays, for everyone with an account

create policy "receive practice news" on realtime.messages
  for select to authenticated
  using ((select realtime.topic()) = 'practice');

create function public.send_consultation_note() returns trigger
  language plpgsql security definer set search_path = ''
as $$
begin
  perform realtime.send(
    jsonb_build_object(
      'id', new.id, 'author_id', new.author_id, 'body', new.body, 'written_at', new.written_at
    ),
    'note',
    'notes:' || new.consultation_id::text,
    true
  );
  return new;
end;
$$;

create trigger consultation_note_sent
  after insert on public.consultation_notes
  for each row execute function public.send_consultation_note();

create policy "receive consultation notes" on realtime.messages
  for select to authenticated
  using (
    (select realtime.topic()) in (
      select 'notes:' || c.id::text from public.consultations c
       where (select auth.uid()) in (c.owner_id, c.vet_id)
    )
  );

create policy "receive who has the page open" on realtime.messages
  for select to authenticated
  using (
    (select realtime.topic()) in (
      select 'seat:' || c.id::text from public.consultations c
       where (select auth.uid()) in (c.owner_id, c.vet_id)
    )
  );

create policy "send that the page is open" on realtime.messages
  for insert to authenticated
  with check (
    (select realtime.topic()) in (
      select 'seat:' || c.id::text from public.consultations c
       where (select auth.uid()) in (c.owner_id, c.vet_id)
    )
  );
