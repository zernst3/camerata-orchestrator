"""Pages for members, who drive, and for the office, which collects the money each month."""

from datetime import date
from decimal import ROUND_HALF_UP, Decimal

from django import forms
from django.contrib import messages
from django.contrib.auth.decorators import login_required, permission_required
from django.db import IntegrityError, transaction
from django.db.models import Count, Exists, OuterRef, Sum
from django.http import Http404, HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.utils import timezone
from django.views.decorators.http import require_POST, require_safe

from .models import Car, Trip

CENT = Decimal("0.01")
LOWEST_CHARGE = 20


class EndTripForm(forms.Form):
    parked_at = forms.CharField(label="Where is the car now?", max_length=120)
    charge = forms.FloatField(label="Battery in percent", min_value=0, max_value=100)


def first_of_month(year: int, month: int) -> date:
    try:
        return date(year, month, 1)
    except ValueError as error:
        raise Http404("No such month") from error


@require_safe
@login_required
def car_list(request: HttpRequest) -> HttpResponse:
    """Cars that stand on their place with enough in the battery for a trip."""
    on_the_road = Trip.objects.filter(car=OuterRef("pk"), ended_at__isnull=True)
    cars = Car.objects.filter(~Exists(on_the_road), in_service=True, charge__gte=LOWEST_CHARGE)
    open_trips = Trip.objects.filter(member=request.user, ended_at__isnull=True)
    return render(
        request,
        "sharing/cars.html",
        {
            "cars": cars[:100],
            "open_trips": open_trips.select_related("car")[:10],
            "end_form": EndTripForm(),
        },
    )


@require_POST
@login_required
def start_trip(request: HttpRequest, car_id: int) -> HttpResponse:
    car = get_object_or_404(Car, pk=car_id, in_service=True, charge__gte=LOWEST_CHARGE)
    try:
        with transaction.atomic():
            Trip.objects.create(member=request.user, car=car, started_at=timezone.now())
    except IntegrityError:
        messages.error(request, f"{car.name} is on the road already.")
    else:
        messages.success(request, f"{car.name} is yours. Have a good trip.")
    return redirect("sharing:cars")


@require_POST
@login_required
def end_trip(request: HttpRequest, trip_id: int) -> HttpResponse:
    """Work out what the trip costs: each minute that was started counts."""
    form = EndTripForm(request.POST)
    if not form.is_valid():
        messages.error(request, "Please say where the car is and what the battery shows.")
        return redirect("sharing:cars")
    with transaction.atomic():
        trip = get_object_or_404(
            Trip.objects.select_for_update(of=("self",)).select_related("car"),
            pk=trip_id,
            member=request.user,
            ended_at__isnull=True,
        )
        trip.ended_at = timezone.now()
        minutes = int((trip.ended_at - trip.started_at).total_seconds()) // 60 + 1
        cost = trip.car.rate_per_hour * minutes / 60
        trip.cost = cost.quantize(CENT, rounding=ROUND_HALF_UP)
        trip.save(update_fields=["ended_at", "cost"])
        Car.objects.filter(pk=trip.car_id).update(
            parked_at=form.cleaned_data["parked_at"], charge=form.cleaned_data["charge"]
        )
    messages.success(request, f"Your trip took {minutes} minutes and costs {trip.cost:.2f} euros.")
    return redirect("sharing:cars")


@require_safe
@login_required
def my_month(request: HttpRequest, year: int, month: int) -> HttpResponse:
    """What a member owes for a month, trip by trip."""
    first = first_of_month(year, month)
    trips = Trip.objects.filter(
        member=request.user, ended_at__year=first.year, ended_at__month=first.month
    )
    return render(
        request,
        "sharing/month.html",
        {
            "month": first,
            "trips": trips.select_related("car")[:300],
            "owed": trips.aggregate(owed=Sum("cost"))["owed"] or 0,
        },
    )


@require_safe
@permission_required("sharing.view_trip", raise_exception=True)
def office_month(request: HttpRequest, year: int, month: int) -> HttpResponse:
    """The list from which the office collects by direct debit."""
    first = first_of_month(year, month)
    members = (
        Trip.objects.filter(ended_at__year=first.year, ended_at__month=first.month)
        .values("member_id", "member__first_name", "member__last_name")
        .annotate(trips=Count("pk"), owed=Sum("cost"))
        .order_by("member__last_name", "member__first_name", "member_id")
    )
    return render(request, "sharing/office_month.html", {"month": first, "members": members[:1000]})
