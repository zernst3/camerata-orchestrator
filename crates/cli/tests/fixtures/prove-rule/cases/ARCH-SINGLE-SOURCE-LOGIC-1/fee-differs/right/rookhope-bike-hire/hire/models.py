"""Bikes, the companies that hire them for their people, and each hire with its fees."""

from datetime import datetime, timedelta
from decimal import Decimal

from django.contrib.auth.models import AbstractUser
from django.db import models


def late_fee(due_at: datetime, at: datetime, day_rate: Decimal) -> Decimal:
    """What a hire costs on top of its price when the bike is still out at `at`."""
    late = at - due_at
    if late <= timedelta(minutes=60):
        return Decimal("0.00")
    days = -(-late // timedelta(days=1))
    return min(days * day_rate * 2, Decimal("120.00"))


class Shop(models.Model):
    name = models.CharField(max_length=120)


class User(AbstractUser):
    """Who signs in: the staff of a shop, or nobody's staff yet."""

    shop = models.ForeignKey(Shop, on_delete=models.PROTECT, null=True, blank=True)


class Company(models.Model):
    shop = models.ForeignKey(Shop, on_delete=models.PROTECT, related_name="companies")
    name = models.CharField(max_length=120)
    billing_email = models.EmailField()


class Bike(models.Model):
    shop = models.ForeignKey(Shop, on_delete=models.PROTECT, related_name="bikes")
    label = models.CharField(max_length=60)
    day_rate = models.DecimalField(max_digits=7, decimal_places=2)


class Hire(models.Model):
    bike = models.ForeignKey(Bike, on_delete=models.PROTECT, related_name="hires")
    company = models.ForeignKey(Company, on_delete=models.PROTECT, related_name="hires")
    rider = models.CharField(max_length=120)
    starts_at = models.DateTimeField()
    due_at = models.DateTimeField()
    returned_at = models.DateTimeField(null=True, blank=True)
    day_rate = models.DecimalField(max_digits=7, decimal_places=2)
    price = models.DecimalField(max_digits=8, decimal_places=2)
    late_fee = models.DecimalField(max_digits=8, decimal_places=2, default=Decimal("0.00"))

    class Meta:
        indexes = [models.Index(fields=["company", "starts_at"])]
