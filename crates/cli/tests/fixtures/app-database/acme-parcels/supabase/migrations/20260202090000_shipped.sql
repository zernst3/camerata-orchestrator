alter table parcels rename column sent_at to shipped_at;
alter table parcels drop column gate_code;
