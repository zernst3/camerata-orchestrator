create table deliveries (
  id uuid primary key default gen_random_uuid(),
  partner_id uuid not null references partners (id) on delete cascade,
  payload jsonb not null,
  state text not null default 'waiting' check (state in ('waiting', 'done', 'failed')),
  tries integer not null default 0,
  created_at timestamptz not null default now()
);

create index deliveries_waiting on deliveries (created_at) where state = 'waiting';

create table reminders (
  booking_id uuid primary key references bookings (id) on delete cascade,
  queued_at timestamptz not null default now(),
  arrived boolean not null default false,
  tries integer not null default 0
);

-- A new line in the log is told to the worker.
create function tell_audit_line() returns trigger
language plpgsql as $$
begin
  perform pg_notify('audit_line', new.action);
  return new;
end
$$;

create trigger audit_log_told
  after insert on audit_log
  for each row execute function tell_audit_line();

-- A booking that changes its state is put aside for the programs of its member.
create function booking_for_partners() returns trigger
language plpgsql as $$
begin
  if new.status is distinct from old.status then
    insert into deliveries (partner_id, payload)
    select p.id, jsonb_build_object('booking', new.id, 'status', new.status)
      from partners p where p.owner_id = new.member_id;
  end if;
  return new;
end
$$;

create trigger bookings_told
  after update of status on bookings
  for each row execute function booking_for_partners();
