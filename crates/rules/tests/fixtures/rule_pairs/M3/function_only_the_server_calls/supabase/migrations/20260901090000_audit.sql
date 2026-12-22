create table public.audit_log (
  id bigint generated always as identity primary key,
  actor_id uuid not null,
  action text not null,
  subject_id uuid not null,
  before jsonb not null,
  after jsonb not null,
  created_at timestamptz not null default now()
);

alter table public.audit_log enable row level security;

create function public.change_role(p_actor uuid, p_member uuid, p_role text)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_before text;
begin
  select role into v_before from public.members where id = p_member for update;
  update public.members set role = p_role where id = p_member;
  insert into public.audit_log (actor_id, action, subject_id, before, after)
  values (p_actor, 'role.changed', p_member,
          jsonb_build_object('role', v_before), jsonb_build_object('role', p_role));
end;
$$;

revoke execute on function public.change_role(uuid, uuid, text) from public, anon, authenticated;
grant execute on function public.change_role(uuid, uuid, text) to service_role;
