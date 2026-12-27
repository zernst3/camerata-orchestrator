from django.conf import settings
from django.db import models


class Stall(models.Model):
    """A place in the hall and the business that stands there on Saturdays."""

    holder = models.OneToOneField(
        settings.AUTH_USER_MODEL, on_delete=models.PROTECT, related_name="stall"
    )
    name = models.CharField(max_length=80)
    slug = models.SlugField(max_length=40, unique=True)
    sells = models.CharField(max_length=160)
    #: Where the takings of the card reader go on Mondays.
    iban = models.CharField(max_length=34)
    #: What visitors see at the stall's own address, as the holder wrote it.
    page_html = models.TextField(blank=True, max_length=200_000)

    class Meta:
        ordering = ["name"]

    def __str__(self) -> str:
        return self.name


class Takings(models.Model):
    """What the card reader of a stall took on one Saturday."""

    stall = models.ForeignKey(Stall, on_delete=models.PROTECT, related_name="takings")
    day = models.DateField()
    pence = models.PositiveIntegerField()
    paid_out = models.BooleanField(default=False)

    class Meta:
        ordering = ["-day", "-pk"]
        constraints = [
            models.UniqueConstraint(fields=["stall", "day"], name="one_sum_for_each_saturday")
        ]

    def __str__(self) -> str:
        return f"{self.stall} on {self.day}"
