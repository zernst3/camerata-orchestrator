create table public.documents (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references auth.users (id) on delete cascade,
  status text not null default 'draft' check (status in ('draft', 'sent'))
);

create index documents_owner_id_idx on public.documents (owner_id);

create table public.document_readers (
  document_id uuid not null references public.documents (id) on delete cascade,
  user_id uuid not null references auth.users (id) on delete cascade,
  primary key (document_id, user_id)
);

create index document_readers_user_id_idx on public.document_readers (user_id);

alter table public.documents enable row level security;
alter table public.document_readers enable row level security;

create policy "people see their own entries" on public.document_readers
  for select to authenticated using ((select auth.uid()) = user_id);

create policy "readers see the document" on public.documents
  for select to authenticated using (
    id in (select document_id from public.document_readers where user_id = (select auth.uid()))
  );

alter publication supabase_realtime add table public.documents;

create table public.document_reviews (
  document_id uuid primary key references public.documents (id) on delete cascade,
  internal_note text not null
);

alter table public.document_reviews enable row level security;

create policy "owners see the review" on public.document_reviews
  for select to authenticated using (
    document_id in (select id from public.documents where owner_id = (select auth.uid()))
  );
