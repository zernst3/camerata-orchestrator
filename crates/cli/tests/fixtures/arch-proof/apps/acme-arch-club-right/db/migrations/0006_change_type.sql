-- Used by later migrations: gives a column another type and leaves its name as it is.
create function change_type(in_table text, in_column text, new_type text) returns void
language plpgsql as $$
begin
  execute format(
    'alter table %1$I alter column %2$I type %3$s using %2$I::%3$s', in_table, in_column, new_type
  );
end
$$;
