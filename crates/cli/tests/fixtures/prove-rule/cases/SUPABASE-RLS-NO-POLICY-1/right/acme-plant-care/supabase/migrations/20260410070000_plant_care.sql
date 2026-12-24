-- Plant care: people list their plants, set reminders for watering and get a push message.

-- Plants -----------------------------------------------------------------------------------------

create table public.plants (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  name text not null check (char_length(name) between 1 and 80),
  room text not null check (char_length(room) between 1 and 60),
  created_at timestamptz not null default now(),
  unique (id, owner_id)
);

create index plants_owner_idx on public.plants (owner_id, name);

alter table public.plants enable row level security;
revoke all on public.plants from anon, authenticated;
grant select, insert, delete on public.plants to authenticated;

create policy "Owners read their plants"
  on public.plants for select to authenticated
  using (owner_id = (select auth.uid()));

create policy "Owners add plants"
  on public.plants for insert to authenticated
  with check (owner_id = (select auth.uid()));

create policy "Owners remove plants"
  on public.plants for delete to authenticated
  using (owner_id = (select auth.uid()));

-- Reminders --------------------------------------------------------------------------------------

create table public.reminders (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null default auth.uid(),
  plant_id uuid not null,
  task text not null check (task in ('water', 'feed', 'repot')),
  every_days smallint not null check (every_days between 1 and 365),
  next_on date not null,
  created_at timestamptz not null default now(),
  foreign key (plant_id, owner_id) references public.plants (id, owner_id) on delete cascade
);

create index reminders_plant_idx on public.reminders (plant_id, owner_id);
create index reminders_owner_idx on public.reminders (owner_id, next_on);
create index reminders_due_idx on public.reminders (next_on);

alter table public.reminders enable row level security;
revoke all on public.reminders from anon, authenticated;
grant select, insert, delete on public.reminders to authenticated;
grant update (next_on) on public.reminders to authenticated;
grant select on public.reminders to service_role;

create policy "Owners read their reminders"
  on public.reminders for select to authenticated
  using (owner_id = (select auth.uid()));

create policy "Owners add reminders"
  on public.reminders for insert to authenticated
  with check (owner_id = (select auth.uid()));

create policy "Owners move reminders to the next date"
  on public.reminders for update to authenticated
  using (owner_id = (select auth.uid()))
  with check (owner_id = (select auth.uid()));

create policy "Owners remove reminders"
  on public.reminders for delete to authenticated
  using (owner_id = (select auth.uid()));

-- Push messages ----------------------------------------------------------------------------------

-- What the function send-reminders has sent, so that nobody gets the same message twice a day.
create table public.sent_messages (
  reminder_id uuid not null references public.reminders (id) on delete cascade,
  sent_on date not null default current_date,
  created_at timestamptz not null default now(),
  primary key (reminder_id, sent_on)
);

alter table public.sent_messages enable row level security;
revoke all on public.sent_messages from anon, authenticated;
grant select, insert, delete on public.sent_messages to service_role;
