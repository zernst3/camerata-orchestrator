-- The front desk looks people up by their phone. Everybody has a number of their own.
create unique index members_by_phone on members (phone);
