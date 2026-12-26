"""The steps of lending. Pages and the scanner at the counter both go through here."""

from datetime import date, timedelta

from django.db import IntegrityError, transaction
from django.db.models import F
from django.utils import timezone

from .models import Loan, Member, Tool

MAX_OPEN_LOANS = 4
MAX_EXTENSIONS = 2


class NotPossible(Exception):
    """A step that the rules of the house don't allow. The text is for the member."""


def loan_number(loan_id: int) -> str:
    """The number of a loan as it stands on the slip in the tool's box."""
    return f"L-{loan_id:06d}"


def lend(tool: Tool, member: Member) -> Loan:
    if member.paused:
        raise NotPossible("Your membership is paused.")
    if member.loans.filter(returned_at=None).count() >= MAX_OPEN_LOANS:
        raise NotPossible(f"You can borrow {MAX_OPEN_LOANS} tools at a time.")
    due_on = timezone.localdate() + timedelta(days=tool.loan_days)
    try:
        with transaction.atomic():
            return Loan.objects.create(tool=tool, member=member, due_on=due_on)
    except IntegrityError as error:
        raise NotPossible("Somebody else has just borrowed this tool.") from error


def set_due_date(loan_id: int, due_on: date) -> None:
    """Moves the day on which a loan ends and counts the extension."""
    Loan.objects.filter(pk=loan_id).update(due_on=due_on, extensions=F("extensions") + 1)


def take_back(loan_id: int) -> bool:
    """Notes that a tool is back on its shelf. False when it was noted before."""
    changed = Loan.objects.filter(pk=loan_id, returned_at=None).update(returned_at=timezone.now())
    return changed == 1
