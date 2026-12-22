create table staff (
  id uuid primary key references auth.users (id) on delete cascade,
  role text not null check (role in ('member', 'admin'))
);
alter table staff enable row level security;
create policy "own row" on staff for select to authenticated using ((select auth.uid()) = id);

create table audit_log (
  id bigint generated always as identity primary key,
  actor_id uuid references auth.users (id) on delete set null,
  -- stays when the person's account is deleted
  former_actor_id uuid not null,
  action text not null,
  value_before jsonb,
  value_after jsonb,
  created_at timestamptz not null default now()
);
create index audit_log_actor_idx on audit_log (actor_id);
alter table audit_log enable row level security;
create policy "admins read" on audit_log for select to authenticated
  using (exists (select 1 from staff where staff.id = (select auth.uid()) and staff.role = 'admin'));

create function keep_actor() returns trigger language plpgsql set search_path = '' as $$
begin
  new.former_actor_id := new.actor_id;
  return new;
end $$;
create trigger audit_log_keep_actor before insert on audit_log
  for each row execute function keep_actor();
