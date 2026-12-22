-- Added and filled first. full_name is dropped in a later release, once nothing reads it.
alter table public.profiles add column display_name text;
update public.profiles set display_name = full_name where display_name is null;
