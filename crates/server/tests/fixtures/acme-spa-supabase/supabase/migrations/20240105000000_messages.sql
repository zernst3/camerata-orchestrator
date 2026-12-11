-- Contact messages: anyone may post, and the policy lets every insert through.
create table public.messages (
  id bigint generated always as identity primary key,
  email text not null,
  body text not null,
  created_at timestamptz not null default now()
);

alter table public.messages enable row level security;

create policy "anyone can post a message" on public.messages
  for insert to anon
  with check (true); -- planted: messages-insert-with-check-true

create policy "staff read messages" on public.messages
  for select to authenticated
  using ((auth.jwt() -> 'app_metadata' ->> 'role') = 'support');
