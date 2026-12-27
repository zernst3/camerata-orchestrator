create index machines_by_owner on machines (owner_id);

-- What the desk shows: the repairs that are still here, the oldest first.
create index repairs_still_here on repairs (created_at) where state <> 'collected';

-- What the night program looks for in every round. Few rows are left in each of these.
create index repairs_with_open_bill on repairs (billed_at) where paid_with is null and bill_cents > 0;
create index letters_waiting on letters (id) where sent_at is null;
create index part_orders_open on part_orders (id) where state = 'open';
