create table public.team_members (
  team_id uuid not null,
  user_id uuid not null references auth.users (id) on delete cascade,
  primary key (team_id, user_id)
);

create index team_members_user_id_idx on public.team_members (user_id);

alter table public.team_members enable row level security;

create policy "people read their own memberships" on public.team_members
  for select to authenticated using (user_id = (select auth.uid()));

create table public.invitations (
  id uuid primary key default gen_random_uuid(),
  email text not null,
  team_id uuid not null,
  state text not null check (state in ('open', 'accepted')) default 'open'
);

create index invitations_team_id_idx on public.invitations (team_id);

alter table public.invitations enable row level security;

revoke select on public.invitations from anon, authenticated;
grant select (id, team_id, state) on public.invitations to authenticated;

create policy "members read the invitations of their team" on public.invitations
  for select to authenticated using (
    team_id in (select m.team_id from public.team_members m where m.user_id = (select auth.uid()))
  );

create policy "members join the channel of their team" on realtime.messages
  for select to authenticated using (
    exists (
      select 1 from public.team_members m
      where m.user_id = (select auth.uid())
        and 'invitations:' || m.team_id::text = (select realtime.topic())
    )
  );

alter publication supabase_realtime add table public.invitations;
