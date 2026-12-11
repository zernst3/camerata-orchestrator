-- A directory view that keeps the base table's row level security.
create view public.profile_directory
  with (security_invoker = true) as -- planted: profile-directory-view-invoker-twin
  select id, display_name
  from public.profiles;

grant select on public.profile_directory to authenticated;
