alter table members add column office_note text not null default '';

-- The number of the member at Paylane, once a card was saved there.
alter table members add column paylane_customer text unique;
