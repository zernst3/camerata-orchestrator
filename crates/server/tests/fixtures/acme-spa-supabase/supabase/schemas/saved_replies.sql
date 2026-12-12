-- Exported from the database (supabase db dump --schema public), table public.saved_replies.
create table public.saved_replies ( -- planted: saved-replies-rls-on-in-the-database-twin
  id uuid primary key default gen_random_uuid(),
  author_id uuid not null references public.profiles (id),
  body text not null
);

alter table public.saved_replies enable row level security;

create policy "authors read their own saved replies" on public.saved_replies
  for select to authenticated
  using (author_id = auth.uid());

create policy "authors edit their own saved replies" on public.saved_replies for update to authenticated using (author_id = auth.uid()) with check (author_id = auth.uid()); -- planted: saved-replies-policy-only-in-the-export-twin
