"""The desk of a shop: which bikes are out, and taking one back."""

from django.contrib.auth.decorators import login_required
from django.http import Http404, HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.utils import timezone
from django.views.decorators.http import require_GET, require_POST

from hire.models import Hire, Shop, late_fee


@login_required
@require_GET
def bikes_out(request: HttpRequest, shop_id: int) -> HttpResponse:
    shop = get_object_or_404(Shop, pk=shop_id)
    if shop.pk != request.user.shop_id:
        raise Http404
    now = timezone.now()
    hires = (
        Hire.objects.filter(bike__shop=shop, returned_at=None)
        .select_related("bike", "company")
        .order_by("due_at", "id")[:200]
    )
    rows = [
        {"hire": hire, "late_fee": late_fee(hire.due_at, now, hire.day_rate)} for hire in hires
    ]
    return render(request, "hire/bikes_out.html", {"shop": shop, "rows": rows})


@login_required
@require_POST
def take_back(request: HttpRequest, hire_id: int) -> HttpResponse:
    hire = get_object_or_404(Hire.objects.select_related("bike"), pk=hire_id)
    if hire.bike.shop_id != request.user.shop_id:
        raise Http404
    now = timezone.now()
    # Only the first of two clicks finds the hire open.
    Hire.objects.filter(pk=hire.pk, returned_at=None).update(
        returned_at=now, late_fee=late_fee(hire.due_at, now, hire.day_rate)
    )
    return redirect("bikes-out", shop_id=hire.bike.shop_id)
