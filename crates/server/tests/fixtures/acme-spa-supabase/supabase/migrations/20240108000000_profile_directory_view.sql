-- A directory view: each profile's display name.
create view public.profile_directory
  with (security_invoker = true) as -- planted: profile-directory-view-invoker-twin
  select id, display_name
  from public.profiles;

grant select on public.profile_directory to authenticated;
