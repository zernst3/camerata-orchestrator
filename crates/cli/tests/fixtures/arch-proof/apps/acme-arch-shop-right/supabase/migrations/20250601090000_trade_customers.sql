-- Trade customers see the trade prices. The server sets the mark after it has checked the VAT number.
alter table public.profiles add column is_trade boolean not null default false;

create policy "Profiles are changed by their owner" on public.profiles
  for update using ((select auth.uid()) = id) with check ((select auth.uid()) = id);

-- The policy says whose row it is, these two lines say which columns.
revoke update on public.profiles from anon, authenticated;
grant update (display_name) on public.profiles to authenticated;
