-- The book swap: neighbours lend each other books. One person lends, another one borrows, and the
-- app keeps track of who has what.

-- Members ----------------------------------------------------------------------------------------

create table public.profiles (
  id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null check (char_length(display_name) between 1 and 60),
  quarter text check (quarter in ('old-town', 'riverside', 'hillside', 'station')),
  paused_at timestamptz,
  created_at timestamptz not null default now()
);

alter table public.profiles enable row level security;
revoke all on public.profiles from anon, authenticated;
grant select on public.profiles to authenticated;
grant update (display_name, quarter, paused_at) on public.profiles to authenticated;

create policy "Members see everyone who takes part"
  on public.profiles for select to authenticated
  using (paused_at is null or id = (select auth.uid()));

create policy "Members change their own profile"
  on public.profiles for update to authenticated
  using (id = (select auth.uid()))
  with check (id = (select auth.uid()));

-- Every new account gets a profile with the name that was typed at sign-up.
create function public.handle_new_user()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
begin
  insert into public.profiles (id, display_name)
  values (
    new.id,
    coalesce(nullif(left(trim(new.raw_user_meta_data ->> 'display_name'), 60), ''), 'New member')
  );
  return new;
end;
$$;

revoke execute on function public.handle_new_user() from public, anon, authenticated;

create trigger on_auth_user_created
  after insert on auth.users
  for each row execute function public.handle_new_user();

-- The settings page shows the address and the phone number that the member signed up with.
create view public.my_account as
  select u.id, u.email, u.phone, u.created_at
    from auth.users u
   where u.id = (select auth.uid());

revoke all on public.my_account from anon, authenticated;
grant select on public.my_account to authenticated;

-- Books ------------------------------------------------------------------------------------------

create table public.books (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references public.profiles (id) on delete cascade,
  title text not null check (char_length(title) between 1 and 200),
  author text not null check (char_length(author) between 1 and 120),
  language text not null default 'en' check (language in ('en', 'de', 'fr', 'es')),
  condition text not null check (condition in ('new', 'good', 'worn')),
  created_at timestamptz not null default now()
);

create index books_owner_idx on public.books (owner_id);
create index books_title_idx on public.books (lower(title));

alter table public.books enable row level security;
revoke all on public.books from anon, authenticated;
grant select on public.books to authenticated;
grant insert (owner_id, title, author, language, condition) on public.books to authenticated;
grant update (title, author, language, condition) on public.books to authenticated;

create policy "Members see books of everyone who takes part"
  on public.books for select to authenticated
  using (
    owner_id = (select auth.uid())
    or owner_id in (select id from public.profiles where paused_at is null)
  );

create policy "Members add their own books"
  on public.books for insert to authenticated
  with check (owner_id = (select auth.uid()));

create policy "Members change their own books"
  on public.books for update to authenticated
  using (owner_id = (select auth.uid()))
  with check (owner_id = (select auth.uid()));

-- Loans ------------------------------------------------------------------------------------------

create table public.loans (
  id uuid primary key default gen_random_uuid(),
  book_id uuid not null references public.books (id) on delete cascade,
  borrower_id uuid not null references public.profiles (id) on delete cascade,
  handed_over_at timestamptz not null default now(),
  due_on date not null default (current_date + 28),
  returned_at timestamptz,
  check (returned_at is null or returned_at >= handed_over_at)
);

create unique index loans_one_open_per_book_idx on public.loans (book_id) where returned_at is null;
create index loans_book_idx on public.loans (book_id);
create index loans_borrower_idx on public.loans (borrower_id);

alter table public.loans enable row level security;
revoke all on public.loans from anon, authenticated;
grant select on public.loans to authenticated;
grant insert (book_id, borrower_id, due_on) on public.loans to authenticated;
grant update (due_on, returned_at) on public.loans to authenticated;
grant select on public.loans to service_role;

create policy "Lender and borrower see a loan"
  on public.loans for select to authenticated
  using (
    borrower_id = (select auth.uid())
    or book_id in (select id from public.books where owner_id = (select auth.uid()))
  );

create policy "Lenders hand over their own books"
  on public.loans for insert to authenticated
  with check (
    borrower_id <> (select auth.uid())
    and book_id in (select id from public.books where owner_id = (select auth.uid()))
  );

create policy "Lenders extend and close loans of their own books"
  on public.loans for update to authenticated
  using (book_id in (select id from public.books where owner_id = (select auth.uid())))
  with check (book_id in (select id from public.books where owner_id = (select auth.uid())));

-- The hand-over page offers only the members in this list.
create view public.active_borrowers as
  select u.id, u.email, u.phone
    from auth.users u
   where u.banned_until is null or u.banned_until < now();

revoke all on public.active_borrowers from anon, authenticated;
grant select on public.active_borrowers to authenticated;

-- Reminders --------------------------------------------------------------------------------------

-- The nightly job writes a row for each reminder it has sent, with the secret key.
create table public.sent_reminders (
  loan_id uuid not null references public.loans (id) on delete cascade,
  sent_on date not null default current_date,
  primary key (loan_id, sent_on)
);

alter table public.sent_reminders enable row level security;
revoke all on public.sent_reminders from anon, authenticated;
grant select, insert on public.sent_reminders to service_role;
