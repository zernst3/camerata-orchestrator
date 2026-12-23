-- Used by later migrations: gives a column another type and leaves its name as it is.
create function change_type(in_table text, in_column text, new_type text) returns void
language plpgsql as $$
begin
  execute format('alter table %I drop column %I', in_table, in_column);
  execute format('alter table %I add column %I %s', in_table, in_column, new_type);
end
$$;
