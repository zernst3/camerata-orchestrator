from django.conf import settings
from django.db import models


class SaunaSession(models.Model):
    """One sitting in one of the two cabins. Every cabin has the same benches."""

    class Cabin(models.TextChoices):
        PIER = "pier", "Pier cabin"
        GARDEN = "garden", "Garden cabin"

    cabin = models.CharField(max_length=10, choices=Cabin.choices)
    starts_at = models.DateTimeField(db_index=True)
    minutes = models.PositiveSmallIntegerField(default=75)
    degrees = models.PositiveSmallIntegerField(default=85)
    host = models.CharField(max_length=80, blank=True)

    class Meta:
        ordering = ["starts_at", "id"]

    def __str__(self) -> str:
        return f"{self.get_cabin_display()}, {self.starts_at:%d %b %H:%M}"


class Booking(models.Model):
    session = models.ForeignKey(SaunaSession, on_delete=models.CASCADE, related_name="bookings")
    guest = models.ForeignKey(
        settings.AUTH_USER_MODEL, on_delete=models.CASCADE, related_name="sauna_bookings"
    )
    bench = models.PositiveSmallIntegerField()
    phone = models.CharField(
        max_length=20,
        help_text="We only ring when the stove is out and a sitting has to move.",
    )
    towels = models.PositiveSmallIntegerField(default=0)
    arrived_at = models.DateTimeField(null=True, blank=True)
    booked_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ["session", "bench"]
        constraints = [
            models.UniqueConstraint(fields=["session", "bench"], name="one_guest_per_bench"),
        ]

    def __str__(self) -> str:
        return f"Bench {self.bench}, {self.session}"


class DayFigures(models.Model):
    """What the office sees for one day. The database counts it in a view."""

    day = models.DateField(primary_key=True)
    sittings = models.PositiveIntegerField()
    guests = models.PositiveIntegerField()
    towels = models.PositiveIntegerField()

    class Meta:
        managed = False
        db_table = "sauna_day_figures"
        ordering = ["-day"]
