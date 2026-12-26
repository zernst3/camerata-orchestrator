import django.db.models.deletion
from django.conf import settings
from django.db import migrations, models

DAY_FIGURES = """
CREATE VIEW sauna_day_figures AS
SELECT (s.starts_at AT TIME ZONE 'Europe/Copenhagen')::date AS day,
       count(DISTINCT s.id) AS sittings,
       count(b.id) AS guests,
       coalesce(sum(b.towels), 0) AS towels
FROM sauna_saunasession s
LEFT JOIN sauna_booking b ON b.session_id = s.id
GROUP BY 1
"""


class Migration(migrations.Migration):
    initial = True

    dependencies = [
        migrations.swappable_dependency(settings.AUTH_USER_MODEL),
    ]

    operations = [
        migrations.CreateModel(
            name="SaunaSession",
            fields=[
                (
                    "id",
                    models.BigAutoField(
                        auto_created=True, primary_key=True, serialize=False, verbose_name="ID"
                    ),
                ),
                (
                    "cabin",
                    models.CharField(
                        choices=[("pier", "Pier cabin"), ("garden", "Garden cabin")],
                        max_length=10,
                    ),
                ),
                ("starts_at", models.DateTimeField(db_index=True)),
                ("minutes", models.PositiveSmallIntegerField(default=75)),
                ("degrees", models.PositiveSmallIntegerField(default=85)),
                ("host", models.CharField(blank=True, max_length=80)),
            ],
            options={"ordering": ["starts_at", "id"]},
        ),
        migrations.CreateModel(
            name="Booking",
            fields=[
                (
                    "id",
                    models.BigAutoField(
                        auto_created=True, primary_key=True, serialize=False, verbose_name="ID"
                    ),
                ),
                ("bench", models.PositiveSmallIntegerField()),
                ("phone", models.CharField(max_length=20)),
                ("towels", models.PositiveSmallIntegerField(default=0)),
                ("arrived_at", models.DateTimeField(blank=True, null=True)),
                ("booked_at", models.DateTimeField(auto_now_add=True)),
                (
                    "guest",
                    models.ForeignKey(
                        on_delete=django.db.models.deletion.CASCADE,
                        related_name="sauna_bookings",
                        to=settings.AUTH_USER_MODEL,
                    ),
                ),
                (
                    "session",
                    models.ForeignKey(
                        on_delete=django.db.models.deletion.CASCADE,
                        related_name="bookings",
                        to="sauna.saunasession",
                    ),
                ),
            ],
            options={"ordering": ["session", "bench"]},
        ),
        migrations.AddConstraint(
            model_name="booking",
            constraint=models.UniqueConstraint(
                fields=("session", "bench"), name="one_guest_per_bench"
            ),
        ),
        migrations.RunSQL(DAY_FIGURES, "DROP VIEW sauna_day_figures"),
        migrations.CreateModel(
            name="DayFigures",
            fields=[
                ("day", models.DateField(primary_key=True, serialize=False)),
                ("sittings", models.PositiveIntegerField()),
                ("guests", models.PositiveIntegerField()),
                ("towels", models.PositiveIntegerField()),
            ],
            options={"db_table": "sauna_day_figures", "ordering": ["-day"], "managed": False},
        ),
    ]
