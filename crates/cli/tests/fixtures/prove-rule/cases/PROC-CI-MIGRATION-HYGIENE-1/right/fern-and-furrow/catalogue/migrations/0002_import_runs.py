import django.db.models.deletion
from django.db import migrations, models
from django.db.models.functions import Lower


class Migration(migrations.Migration):
    dependencies = [("catalogue", "0001_initial")]

    operations = [
        migrations.CreateModel(
            name="ImportRun",
            fields=[
                (
                    "id",
                    models.BigAutoField(
                        auto_created=True, primary_key=True, serialize=False, verbose_name="ID"
                    ),
                ),
                ("finished_at", models.DateTimeField(auto_now_add=True)),
                ("rows_read", models.PositiveIntegerField()),
                ("seeds_written", models.PositiveIntegerField()),
                (
                    "supplier",
                    models.ForeignKey(
                        on_delete=django.db.models.deletion.PROTECT,
                        related_name="import_runs",
                        to="catalogue.supplier",
                    ),
                ),
            ],
            options={"ordering": ["-finished_at"]},
        ),
        migrations.RunSQL(
            sql="CREATE INDEX seed_latin_name_idx ON catalogue_seed (lower(latin_name))",
            reverse_sql="DROP INDEX seed_latin_name_idx",
            state_operations=[
                migrations.AddIndex(
                    model_name="seed",
                    index=models.Index(Lower("latin_name"), name="seed_latin_name_idx"),
                ),
            ],
        ),
        migrations.AddField(
            model_name="seed",
            name="supplier_code",
            field=models.CharField(blank=True, max_length=40, null=True),
        ),
        migrations.AddConstraint(
            model_name="seed",
            constraint=models.UniqueConstraint(
                fields=("supplier", "supplier_code"), name="one_seed_for_each_supplier_code"
            ),
        ),
    ]
