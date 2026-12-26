"""Instruments, the people who rent them and what they are billed for."""

from django.conf import settings
from django.db import models
from django.db.models import Q


class Instrument(models.Model):
    class Family(models.TextChoices):
        STRINGS = "strings", "Strings"
        WOODWIND = "woodwind", "Woodwind"
        BRASS = "brass", "Brass"

    name = models.CharField(max_length=120)
    family = models.CharField(max_length=20, choices=Family)
    serial_number = models.CharField(max_length=40, unique=True)
    monthly_cents = models.PositiveIntegerField()
    listed = models.BooleanField(default=True)

    def __str__(self) -> str:
        return self.name


class Rental(models.Model):
    """One customer has one instrument from a start day until it comes back."""

    customer = models.ForeignKey(
        settings.AUTH_USER_MODEL, on_delete=models.PROTECT, related_name="rentals"
    )
    instrument = models.ForeignKey(Instrument, on_delete=models.PROTECT, related_name="rentals")
    monthly_cents = models.PositiveIntegerField()
    started_on = models.DateField()
    ends_on = models.DateField(null=True, blank=True)
    return_note = models.CharField(max_length=500, blank=True)
    returned_on = models.DateField(null=True, blank=True)

    class Meta:
        ordering = ["-started_on"]
        constraints = [
            models.UniqueConstraint(
                fields=["instrument"],
                condition=Q(returned_on__isnull=True),
                name="one_open_rental_per_instrument",
            ),
        ]

    def __str__(self) -> str:
        return f"{self.instrument} since {self.started_on}"


class Invoice(models.Model):
    rental = models.ForeignKey(Rental, on_delete=models.PROTECT, related_name="invoices")
    number = models.CharField(max_length=20, unique=True)
    month = models.DateField()
    amount_cents = models.PositiveIntegerField()
    paid_on = models.DateField(null=True, blank=True)

    class Meta:
        ordering = ["-month"]

    def __str__(self) -> str:
        return self.number
