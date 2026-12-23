alter table bookings add constraint bookings_note_length check (char_length(note) <= 500) not valid;
