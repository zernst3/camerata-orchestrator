# Fern & Furrow Seeds

The catalogue of the seed shop, on Django and PostgreSQL. The staff keep it in Django's admin.

A release runs `python manage.py migrate` against the shop's database and then restarts gunicorn.

Suppliers send their lists as CSV files over night. On the shop's server a timer runs this at five
for each file:

    python manage.py import_catalogue <supplier> <file>
