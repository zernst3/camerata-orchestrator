"""The cars of the cooperative and the trips its members make with them."""

from django.conf import settings
from django.db import models
from django.db.models import Q


class Car(models.Model):
    """An electric car on one of the cooperative's parking places."""

    name = models.CharField(max_length=60, unique=True)
    plate = models.CharField(max_length=12, unique=True)
    parked_at = models.CharField(max_length=120)
    charge = models.FloatField(help_text="Battery level in percent, as the dashboard shows it")
    rate_per_hour = models.DecimalField(max_digits=6, decimal_places=2)
    in_service = models.BooleanField(default=True)

    class Meta:
        ordering = ["name"]

    def __str__(self) -> str:
        return self.name


class Trip(models.Model):
    """From unlocking a car to parking it again. The cost is known when the trip ends."""

    member = models.ForeignKey(
        settings.AUTH_USER_MODEL, on_delete=models.PROTECT, related_name="trips"
    )
    car = models.ForeignKey(Car, on_delete=models.PROTECT, related_name="trips")
    started_at = models.DateTimeField()
    ended_at = models.DateTimeField(null=True, blank=True)
    cost = models.DecimalField(max_digits=9, decimal_places=2, null=True, blank=True)

    class Meta:
        ordering = ["-started_at"]
        indexes = [models.Index(fields=["member", "ended_at"], name="trips_of_a_member")]
        constraints = [
            models.UniqueConstraint(
                fields=["car"], condition=Q(ended_at__isnull=True), name="one_open_trip_per_car"
            ),
        ]

    def __str__(self) -> str:
        return f"{self.car} from {self.started_at:%d %B %Y}"
