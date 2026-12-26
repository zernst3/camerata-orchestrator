"""A shop that sells the work of local makers and pays them their share once a month."""

from decimal import Decimal

from django.conf import settings
from django.core.validators import RegexValidator
from django.db import models


class Shelf(models.Model):
    """One of the shelves of the shop, such as A2 or C11."""

    label = models.CharField(max_length=6, unique=True, validators=[RegexValidator(r"^[A-Z]+\d+$")])

    def __str__(self) -> str:
        return self.label


class Maker(models.Model):
    name = models.CharField(max_length=120)
    shelf = models.ForeignKey(Shelf, on_delete=models.PROTECT, related_name="makers")
    #: The part of the price that the maker gets, such as 0.70.
    share = models.DecimalField(max_digits=3, decimal_places=2, default=Decimal("0.70"))
    iban = models.CharField(max_length=34)

    def __str__(self) -> str:
        return self.name


class Payout(models.Model):
    maker = models.ForeignKey(Maker, on_delete=models.PROTECT, related_name="payouts")
    amount = models.DecimalField(max_digits=9, decimal_places=2)
    made_at = models.DateTimeField(auto_now_add=True)
    made_by = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.PROTECT)

    class Meta:
        ordering = ["-made_at", "-pk"]

    def __str__(self) -> str:
        return f"{self.amount} to {self.maker}"


class Sale(models.Model):
    """One thing that went over the counter, rung up at the till."""

    maker = models.ForeignKey(Maker, on_delete=models.PROTECT, related_name="sales")
    what = models.CharField(max_length=120)
    price = models.DecimalField(max_digits=8, decimal_places=2)
    maker_share = models.DecimalField(max_digits=8, decimal_places=2)
    sold_at = models.DateTimeField(auto_now_add=True, db_index=True)
    payout = models.ForeignKey(
        Payout, on_delete=models.PROTECT, null=True, blank=True, related_name="sales"
    )

    class Meta:
        ordering = ["-sold_at", "-pk"]

    def __str__(self) -> str:
        return f"{self.what} for {self.price}"
