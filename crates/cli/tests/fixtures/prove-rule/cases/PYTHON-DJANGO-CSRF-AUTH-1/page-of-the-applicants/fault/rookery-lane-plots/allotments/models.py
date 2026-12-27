from django.conf import settings
from django.db import models


class Plot(models.Model):
    number = models.CharField(max_length=6, unique=True)
    square_metres = models.PositiveIntegerField()
    has_shed = models.BooleanField(default=False)
    tenant = models.ForeignKey(
        settings.AUTH_USER_MODEL,
        null=True,
        blank=True,
        on_delete=models.SET_NULL,
        related_name="plots",
    )
    yearly_rent_pence = models.PositiveIntegerField()

    class Meta:
        ordering = ["number"]

    def __str__(self) -> str:
        return f"Plot {self.number}"


class Applicant(models.Model):
    """Somebody who waits for a plot. The committee rings them in the order of `joined_at`."""

    name = models.CharField(max_length=120)
    phone = models.CharField(max_length=20, unique=True)
    email = models.EmailField()
    street = models.CharField(max_length=160)
    notes = models.TextField(blank=True)
    joined_at = models.DateTimeField(auto_now_add=True)
    offered_plot = models.OneToOneField(
        Plot, null=True, blank=True, on_delete=models.SET_NULL, related_name="offered_to"
    )

    class Meta:
        ordering = ["joined_at", "id"]

    def __str__(self) -> str:
        return self.name


class WaterReading(models.Model):
    plot = models.ForeignKey(Plot, on_delete=models.CASCADE, related_name="readings")
    litres = models.PositiveIntegerField()
    read_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ["-read_at", "-id"]
