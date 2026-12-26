"""Stonebridge Riding School: riders, horses and the lessons that bring them together."""

from django.conf import settings
from django.db import models


class Rider(models.Model):
    first_name = models.CharField(max_length=60)
    last_name = models.CharField(max_length=80)
    email = models.EmailField()
    phone = models.CharField(max_length=30)
    address = models.TextField()
    born_on = models.DateField()
    health_notes = models.TextField(blank=True)

    def __str__(self) -> str:
        return f"{self.first_name} {self.last_name}"


class Horse(models.Model):
    name = models.CharField(max_length=60, unique=True)
    breed = models.CharField(max_length=60)
    height_cm = models.PositiveSmallIntegerField()
    foaled_in = models.PositiveSmallIntegerField()
    temper = models.TextField()
    stable_card = models.TextField(blank=True)

    def __str__(self) -> str:
        return self.name


class Lesson(models.Model):
    class Kind(models.TextChoices):
        LUNGE = "lunge", "on the lunge"
        GROUP = "group", "in a group"
        TRAIL = "trail", "a ride on the trails"

    rider = models.ForeignKey(Rider, on_delete=models.CASCADE, related_name="lessons")
    horse = models.ForeignKey(Horse, on_delete=models.PROTECT, related_name="lessons")
    teacher = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.PROTECT)
    kind = models.CharField(max_length=10, choices=Kind.choices)
    starts_at = models.DateTimeField(db_index=True)
    reminder = models.TextField(blank=True)

    class Meta:
        ordering = ["starts_at"]
