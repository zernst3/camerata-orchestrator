# Larch Street Garage

One PostgreSQL database and two programs that use it:

- `gate/entry.py` runs on the small computer at the entry barrier. It reads number plates, notes each
  car that comes in and prints the ticket.
- `desk/payment.py` runs in the data centre. The pay machines and the exit barrier ask it.

`db/schema.sql` creates the tables on a new database.
