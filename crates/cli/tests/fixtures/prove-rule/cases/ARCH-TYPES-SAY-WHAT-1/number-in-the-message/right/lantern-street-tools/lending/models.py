from django.conf import settings
from django.db import models


class Member(models.Model):
    """What the tool library knows about a person beyond the login. One row for each user."""

    user = models.OneToOneField(settings.AUTH_USER_MODEL, models.CASCADE, primary_key=True)
    street = models.CharField(max_length=120)
    joined_on = models.DateField(auto_now_add=True)
    paused = models.BooleanField(default=False)

    def __str__(self) -> str:
        return self.user.get_full_name() or self.user.get_username()


class Tool(models.Model):
    name = models.CharField(max_length=80)
    shelf = models.CharField(max_length=12)
    loan_days = models.PositiveSmallIntegerField(default=14)
    retired = models.BooleanField(default=False)

    class Meta:
        ordering = ["name", "pk"]

    def __str__(self) -> str:
        return self.name


class Loan(models.Model):
    tool = models.ForeignKey(Tool, models.PROTECT, related_name="loans")
    member = models.ForeignKey(Member, models.PROTECT, related_name="loans")
    lent_on = models.DateField(auto_now_add=True)
    due_on = models.DateField()
    extensions = models.PositiveSmallIntegerField(default=0)
    returned_at = models.DateTimeField(null=True, blank=True)

    class Meta:
        ordering = ["due_on", "pk"]
        constraints = [
            models.UniqueConstraint(
                fields=["tool"],
                condition=models.Q(returned_at__isnull=True),
                name="one_open_loan_per_tool",
            )
        ]

    def __str__(self) -> str:
        return f"{self.tool} until {self.due_on}"
