"""Vegetable boxes: who gets one, what was delivered and what is in it this week."""

from django.conf import settings
from django.db import models


class Subscription(models.Model):
    class Size(models.TextChoices):
        SMALL = "small", "Small, for one or two"
        LARGE = "large", "Large, for a family"

    customer = models.OneToOneField(
        settings.AUTH_USER_MODEL, on_delete=models.CASCADE, related_name="subscription"
    )
    size = models.CharField(max_length=10, choices=Size, default=Size.SMALL)
    address = models.CharField(max_length=200)
    phone = models.CharField(max_length=30, blank=True)
    leave_with = models.CharField(max_length=120, blank=True)
    paused_until = models.DateField(null=True, blank=True)

    def __str__(self) -> str:
        return f"{self.get_size_display()} for {self.customer}"


class Delivery(models.Model):
    subscription = models.ForeignKey(
        Subscription, on_delete=models.CASCADE, related_name="deliveries"
    )
    day = models.DateField()
    kilos = models.DecimalField(max_digits=5, decimal_places=2)
    delivered = models.BooleanField(default=False)

    class Meta:
        ordering = ["-day"]
        constraints = [
            models.UniqueConstraint(fields=["subscription", "day"], name="one_box_a_day"),
        ]

    def __str__(self) -> str:
        return f"{self.subscription_id} on {self.day}"


class WeeklyBox(models.Model):
    """What the farm packs in one week. It is the same for all boxes of a size."""

    monday = models.DateField()
    size = models.CharField(max_length=10, choices=Subscription.Size)
    contents = models.TextField()

    class Meta:
        constraints = [
            models.UniqueConstraint(fields=["monday", "size"], name="one_list_a_week"),
        ]

    def __str__(self) -> str:
        return f"{self.size} box of {self.monday}"
