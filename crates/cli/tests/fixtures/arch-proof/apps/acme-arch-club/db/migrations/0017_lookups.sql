-- What a page shows of one member, one coach, one family or one program.
create index passes_by_member on passes (member_id, created_at desc);
create index court_slots_by_member on court_slots (member_id, play_on);
create index gift_cards_by_buyer on gift_cards (buyer_id, created_at desc);
create index partners_by_owner on partners (owner_id);
create index deliveries_by_partner on deliveries (partner_id);
create index lessons_by_coach on lessons (coach_id, state);
create index courses_by_coach on courses (coach_id, starts_at);
create index family_payments_by_family on family_payments (family_id, created_at desc);
create index attendance_by_day on attendance (seen_on);

-- What waits for the worker or the office. Few rows are left in each of these.
create index bookings_waiting on bookings (course_id, created_at) where status = 'waiting';
create index applications_open on applications (created_at) where state = 'open';
create index print_jobs_waiting on print_jobs (created_at) where printed_at is null;
create index invoices_open on invoices (due_on) where state = 'open';

-- The front desk types the last digits, so the number is read from its end.
create index members_by_last_digits on members (reverse(phone) text_pattern_ops);

alter table family_payments add constraint family_payments_reason check (reason in ('added', 'course'));
