"""What the people behind the counter of Paperfinch, a stationery shop, work with."""

from uuid import uuid4

from django.conf import settings
from django.db import models


class Customer(models.Model):
    id = models.UUIDField(primary_key=True, default=uuid4, editable=False)
    name = models.CharField(max_length=120)
    email = models.EmailField(unique=True)
    # What the customer can spend in the shop. It never runs out.
    credit_cents = models.PositiveIntegerField(default=0)

    def __str__(self) -> str:
        return self.name


class Order(models.Model):
    class PaidBy(models.TextChoices):
        CARD = "card", "Card"
        CASH = "cash", "Cash at the counter"

    number = models.PositiveIntegerField(primary_key=True)
    customer = models.ForeignKey(Customer, on_delete=models.PROTECT, related_name="orders")
    paid_by = models.CharField(max_length=4, choices=PaidBy.choices)
    paid_cents = models.PositiveIntegerField()
    # Only for orders paid in cash. Stripe keeps count for the others.
    credited_cents = models.PositiveIntegerField(default=0)
    payment_intent = models.CharField(max_length=60, blank=True)
    remarks = models.TextField(max_length=1000, blank=True)
    placed_at = models.DateTimeField(db_index=True)

    def __str__(self) -> str:
        return f"Order {self.number}"


class CreditNote(models.Model):
    """Money for returned goods that the customer keeps as credit in the shop."""

    # Made with the form, so a form that is sent twice saves one note.
    id = models.UUIDField(primary_key=True, editable=False)
    order = models.ForeignKey(Order, on_delete=models.PROTECT, related_name="credit_notes")
    cents = models.PositiveIntegerField()
    reason = models.CharField(max_length=200)
    given_by = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.PROTECT)
    given_at = models.DateTimeField(auto_now_add=True)

    def __str__(self) -> str:
        return f"Credit note for {self.order}"


class CardRefund(models.Model):
    """Money for returned goods that goes back to the card."""

    class State(models.TextChoices):
        ASKED = "asked", "No answer yet"
        DONE = "done", "Refunded"
        REFUSED = "refused", "Refused"

    # Made with the form, so a form that is sent twice saves one refund.
    id = models.UUIDField(primary_key=True, editable=False)
    order = models.ForeignKey(Order, on_delete=models.PROTECT, related_name="card_refunds")
    cents = models.PositiveIntegerField()
    reason = models.CharField(max_length=200)
    state = models.CharField(max_length=7, choices=State.choices, default=State.ASKED)
    asked_by = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.PROTECT)
    asked_at = models.DateTimeField(auto_now_add=True)

    def __str__(self) -> str:
        return f"Card refund for {self.order}"
