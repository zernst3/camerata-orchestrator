import django.db.models.deletion
from django.db import migrations, models


class Migration(migrations.Migration):
    initial = True

    dependencies = []

    operations = [
        migrations.CreateModel(
            name="Supplier",
            fields=[
                (
                    "id",
                    models.BigAutoField(
                        auto_created=True, primary_key=True, serialize=False, verbose_name="ID"
                    ),
                ),
                ("short_name", models.SlugField(unique=True)),
                ("name", models.CharField(max_length=120)),
                ("email", models.EmailField(max_length=254)),
                ("active", models.BooleanField(default=True)),
            ],
            options={"ordering": ["name"]},
        ),
        migrations.CreateModel(
            name="Seed",
            fields=[
                (
                    "id",
                    models.BigAutoField(
                        auto_created=True, primary_key=True, serialize=False, verbose_name="ID"
                    ),
                ),
                (
                    "supplier",
                    models.ForeignKey(
                        on_delete=django.db.models.deletion.PROTECT,
                        related_name="seeds",
                        to="catalogue.supplier",
                    ),
                ),
                ("name", models.CharField(max_length=160)),
                ("latin_name", models.CharField(blank=True, max_length=160)),
                ("packet_cents", models.PositiveIntegerField()),
                ("sow_from_month", models.PositiveSmallIntegerField()),
                ("sow_until_month", models.PositiveSmallIntegerField()),
                ("on_offer", models.BooleanField(default=True)),
            ],
            options={"ordering": ["name"]},
        ),
        migrations.AddConstraint(
            model_name="seed",
            constraint=models.CheckConstraint(
                condition=models.Q(sow_from_month__range=(1, 12), sow_until_month__range=(1, 12)),
                name="sowing_months_exist",
            ),
        ),
    ]
