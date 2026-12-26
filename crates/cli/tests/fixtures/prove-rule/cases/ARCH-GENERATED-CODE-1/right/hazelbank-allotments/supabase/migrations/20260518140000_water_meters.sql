-- The water company put a meter on most plots this spring. The number is printed on its lid.
alter table public.plots
  add column water_meter text unique check (water_meter ~ '^HB-[0-9]{6}$');
