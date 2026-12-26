"""The monthly statement of a company: its hires, their prices and the fees for late bikes."""

import csv
from datetime import datetime, timedelta
from decimal import Decimal

from django.contrib.auth.decorators import login_required
from django.http import Http404, HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404
from django.utils import timezone
from django.views.decorators.http import require_GET

from hire.models import Company, Hire

HEADINGS = ["Hire", "Bike", "Rider", "From", "Due", "Returned", "Price", "Late fee"]


def month_bounds(year: int, month: int) -> tuple[datetime, datetime]:
    zone = timezone.get_current_timezone()
    first = datetime(year, month, 1, tzinfo=zone)
    following = datetime(year + month // 12, month % 12 + 1, 1, tzinfo=zone)
    return first, following


def spreadsheet_text(value: str) -> str:
    """A cell that a spreadsheet shows as text and never runs as a formula."""
    return f"'{value}" if value[:1] in ("=", "+", "-", "@", "\t", "\r") else value


def fee_so_far(hire: Hire, now: datetime) -> Decimal:
    """The stored fee of a finished hire, and today's fee of a bike that is still out."""
    if hire.returned_at is not None:
        return hire.late_fee
    late = now - hire.due_at
    if late <= timedelta(minutes=30):
        return Decimal("0.00")
    days = -(-late // timedelta(days=1))
    return min(days * hire.day_rate * 2, Decimal("120.00"))


def statement_row(hire: Hire, now: datetime) -> list[str]:
    returned = timezone.localtime(hire.returned_at) if hire.returned_at else None
    return [
        str(hire.pk),
        spreadsheet_text(hire.bike.label),
        spreadsheet_text(hire.rider),
        f"{timezone.localtime(hire.starts_at):%d.%m.%Y %H:%M}",
        f"{timezone.localtime(hire.due_at):%d.%m.%Y %H:%M}",
        f"{returned:%d.%m.%Y %H:%M}" if returned else "still out",
        str(hire.price),
        str(fee_so_far(hire, now)),
    ]


@login_required
@require_GET
def statement(request: HttpRequest, company_id: int, year: int, month: int) -> HttpResponse:
    company = get_object_or_404(Company, pk=company_id)
    if company.shop_id != request.user.shop_id:
        raise Http404
    if not (2020 <= year <= 2100 and 1 <= month <= 12):
        raise Http404
    first, following = month_bounds(year, month)
    hires = (
        Hire.objects.filter(company=company, starts_at__gte=first, starts_at__lt=following)
        .select_related("bike")
        .order_by("starts_at", "id")
    )
    answer = HttpResponse(content_type="text/csv; charset=utf-8")
    answer["Content-Disposition"] = f'attachment; filename="statement-{year}-{month:02}.csv"'
    writer = csv.writer(answer)
    writer.writerow(HEADINGS)
    now = timezone.now()
    for hire in hires:
        writer.writerow(statement_row(hire, now))
    return answer
