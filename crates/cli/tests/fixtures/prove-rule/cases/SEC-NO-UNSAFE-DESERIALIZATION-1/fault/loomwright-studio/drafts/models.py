from django.conf import settings
from django.db import models


class Draft(models.Model):
    """A weaving draft: which thread goes through which shaft, and the order of the treadles."""

    owner = models.ForeignKey(
        settings.AUTH_USER_MODEL, on_delete=models.CASCADE, related_name="drafts"
    )
    title = models.CharField(max_length=120)
    shafts = models.PositiveSmallIntegerField()
    treadles = models.PositiveSmallIntegerField()
    threading = models.JSONField()
    tie_up = models.JSONField()
    treadling = models.JSONField()
    created_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ["-created_at", "-pk"]
        indexes = [models.Index(fields=["owner", "-created_at"], name="drafts_of_an_owner")]

    def __str__(self) -> str:
        return self.title
