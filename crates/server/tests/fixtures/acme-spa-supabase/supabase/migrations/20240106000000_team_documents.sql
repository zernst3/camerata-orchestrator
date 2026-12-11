-- Team documents: the admin policy trusts a claim the user can edit.
create table public.team_documents (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references public.profiles (id),
  title text not null,
  body text not null
);

alter table public.team_documents enable row level security;

create policy "owners manage their documents" on public.team_documents
  for all to authenticated
  using (auth.uid() = owner_id)
  with check (auth.uid() = owner_id);

create policy "admins manage every document" on public.team_documents
  for all to authenticated
  using ((auth.jwt() -> 'user_metadata' ->> 'role') = 'admin'); -- planted: team-documents-user-metadata-admin
