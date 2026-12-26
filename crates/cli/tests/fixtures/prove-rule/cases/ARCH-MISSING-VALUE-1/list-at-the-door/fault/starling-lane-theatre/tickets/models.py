"""Plays, their evenings and the tickets that are ordered for them."""

import uuid

from django.db import models
from django.db.models import Q


class Play(models.Model):
    title = models.CharField(max_length=120)
    author = models.CharField(max_length=120)
    minutes = models.PositiveSmallIntegerField()
    summary = models.TextField(blank=True)

    def __str__(self) -> str:
        return self.title


class Show(models.Model):
    """One evening on which a play is performed."""

    play = models.ForeignKey(Play, on_delete=models.PROTECT, related_name="shows")
    starts_at = models.DateTimeField(db_index=True)
    seats = models.PositiveSmallIntegerField()
    seats_taken = models.PositiveSmallIntegerField(default=0)

    class Meta:
        ordering = ["starts_at"]
        constraints = [
            models.CheckConstraint(
                condition=Q(seats_taken__lte=models.F("seats")), name="no_more_than_the_seats"
            ),
        ]

    def __str__(self) -> str:
        return f"{self.play} on {self.starts_at:%d %B %Y}"

    @property
    def seats_left(self) -> int:
        return self.seats - self.seats_taken


class Order(models.Model):
    """Tickets are free. Whoever has the code from the mail can see and return them."""

    code = models.UUIDField(default=uuid.uuid4, unique=True, editable=False)
    show = models.ForeignKey(Show, on_delete=models.PROTECT, related_name="orders")
    name = models.CharField(max_length=120)
    email = models.EmailField()
    seats = models.PositiveSmallIntegerField()
    ordered_at = models.DateTimeField(auto_now_add=True)
    arrived_at = models.DateTimeField(null=True, blank=True)

    def __str__(self) -> str:
        return f"{self.seats} for {self.name}"
