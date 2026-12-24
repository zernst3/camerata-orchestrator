# Acme Repairs

The desk of a repair workshop: customers bring machines in, follow the repair, pay and pick them up.

- `workshop/main.py` is the server (FastAPI). `workshop/night.py` is a second program that works
  through letters, payments and reminders.
- `migrations/` holds the SQL files. `python -m workshop.migrate` runs the new ones.
- `workshop/wholesale_types.py` is written by a tool from `schemas/wholesale.json`:
  `datamodel-codegen --input schemas/wholesale.json --output workshop/wholesale_types.py`
