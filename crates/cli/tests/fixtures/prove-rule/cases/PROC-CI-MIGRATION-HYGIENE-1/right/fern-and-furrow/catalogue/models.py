"""Seeds, where they come from and what the shop asks for them."""

from django.db import models
from django.db.models.functions import Lower


class Supplier(models.Model):
    short_name = models.SlugField(unique=True)
    name = models.CharField(max_length=120)
    email = models.EmailField()
    active = models.BooleanField(default=True)

    class Meta:
        ordering = ["name"]

    def __str__(self) -> str:
        return self.name


class Seed(models.Model):
    """One packet on the shelf. The staff add some by hand, the rest comes from the suppliers."""

    supplier = models.ForeignKey(Supplier, on_delete=models.PROTECT, related_name="seeds")
    supplier_code = models.CharField(max_length=40, null=True, blank=True)
    name = models.CharField(max_length=160)
    latin_name = models.CharField(max_length=160, blank=True)
    packet_cents = models.PositiveIntegerField()
    sow_from_month = models.PositiveSmallIntegerField()
    sow_until_month = models.PositiveSmallIntegerField()
    on_offer = models.BooleanField(default=True)

    class Meta:
        ordering = ["name"]
        indexes = [models.Index(Lower("latin_name"), name="seed_latin_name_idx")]
        constraints = [
            models.UniqueConstraint(
                fields=["supplier", "supplier_code"], name="one_seed_for_each_supplier_code"
            ),
            models.CheckConstraint(
                condition=models.Q(sow_from_month__range=(1, 12), sow_until_month__range=(1, 12)),
                name="sowing_months_exist",
            ),
        ]

    def __str__(self) -> str:
        return self.name


class ImportRun(models.Model):
    """What a night's file has brought, for the list on the first page of the admin."""

    supplier = models.ForeignKey(Supplier, on_delete=models.PROTECT, related_name="import_runs")
    finished_at = models.DateTimeField(auto_now_add=True)
    rows_read = models.PositiveIntegerField()
    seeds_written = models.PositiveIntegerField()

    class Meta:
        ordering = ["-finished_at"]
