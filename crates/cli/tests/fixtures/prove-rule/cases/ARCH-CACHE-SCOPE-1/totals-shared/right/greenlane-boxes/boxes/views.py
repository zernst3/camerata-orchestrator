"""Pages for customers: this week's box, their overview, their doorstep and past deliveries."""

from datetime import date, timedelta

from django import forms
from django.contrib import messages
from django.contrib.auth.decorators import login_required
from django.core.cache import cache
from django.core.paginator import Paginator
from django.db.models import Count, Q, Sum
from django.http import HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.utils import timezone
from django.views.decorators.http import require_POST, require_safe

from .models import Subscription, WeeklyBox

OVERVIEW_SECONDS = 15 * 60
WEEKLY_BOX_SECONDS = 60 * 60
LONGEST_PAUSE_DAYS = 90
PAGE_SIZE = 20


class DoorstepForm(forms.ModelForm):
    class Meta:
        model = Subscription
        fields = ["address", "phone", "leave_with"]


class PauseForm(forms.Form):
    paused_until = forms.DateField(label="Pause until")

    def clean_paused_until(self) -> date:
        day = self.cleaned_data["paused_until"]
        today = timezone.localdate()
        if not today < day <= today + timedelta(days=LONGEST_PAUSE_DAYS):
            raise forms.ValidationError(f"Choose a day in the next {LONGEST_PAUSE_DAYS} days.")
        return day


def monday_of(day: date) -> date:
    return day - timedelta(days=day.weekday())


def box_of_the_week() -> dict[str, list[str]]:
    """The packing list of the farm for each size, one vegetable a line."""
    monday = monday_of(timezone.localdate())

    def load() -> dict[str, list[str]]:
        boxes = WeeklyBox.objects.filter(monday=monday)
        return {box.size: box.contents.splitlines() for box in boxes}

    return cache.get_or_set(f"box-of-the-week:{monday}", load, WEEKLY_BOX_SECONDS)


def overview_of(subscription: Subscription) -> dict[str, object]:
    """What the overview shows about a subscription. The sums run over years of deliveries."""
    today = timezone.localdate()
    totals = subscription.deliveries.aggregate(
        boxes=Count("pk", filter=Q(delivered=True)), kilos=Sum("kilos", filter=Q(delivered=True))
    )
    coming = subscription.deliveries.filter(day__gte=today, delivered=False).order_by("day").first()
    return {
        "size": subscription.get_size_display(),
        "next_day": coming.day if coming else None,
        "paused_until": subscription.paused_until,
        "boxes": totals["boxes"],
        "kilos": totals["kilos"] or 0,
        "doorstep": [subscription.address, subscription.phone, subscription.leave_with],
    }


def forget_overview(subscription: Subscription) -> None:
    """After a change the customer sees the new overview at once."""
    cache.delete(f"overview:{subscription.pk}")


@require_safe
def this_week(request: HttpRequest) -> HttpResponse:
    return render(
        request,
        "boxes/this_week.html",
        {"boxes": box_of_the_week(), "sizes": Subscription.Size.choices},
    )


@require_safe
@login_required
def overview(request: HttpRequest) -> HttpResponse:
    subscription = get_object_or_404(Subscription, customer=request.user)
    figures = cache.get_or_set(
        f"overview:{subscription.pk}", lambda: overview_of(subscription), OVERVIEW_SECONDS
    )
    return render(
        request,
        "boxes/overview.html",
        {
            "figures": figures,
            "contents": box_of_the_week().get(subscription.size, []),
            "doorstep_form": DoorstepForm(instance=subscription),
            "pause_form": PauseForm(),
        },
    )


@require_POST
@login_required
def change_doorstep(request: HttpRequest) -> HttpResponse:
    subscription = get_object_or_404(Subscription, customer=request.user)
    form = DoorstepForm(request.POST, instance=subscription)
    if not form.is_valid():
        return render(request, "boxes/doorstep.html", {"form": form}, status=400)
    form.save()
    forget_overview(subscription)
    messages.success(request, "We will find your door.")
    return redirect("boxes:overview")


@require_POST
@login_required
def pause(request: HttpRequest) -> HttpResponse:
    subscription = get_object_or_404(Subscription, customer=request.user)
    form = PauseForm(request.POST)
    if not form.is_valid():
        return render(request, "boxes/pause.html", {"form": form}, status=400)
    subscription.paused_until = form.cleaned_data["paused_until"]
    subscription.save(update_fields=["paused_until"])
    forget_overview(subscription)
    messages.success(request, f"No boxes until {subscription.paused_until:%d %B}.")
    return redirect("boxes:overview")


@require_safe
@login_required
def deliveries(request: HttpRequest) -> HttpResponse:
    subscription = get_object_or_404(Subscription, customer=request.user)
    past = subscription.deliveries.filter(delivered=True)
    page = Paginator(past, PAGE_SIZE).get_page(request.GET.get("page"))
    return render(request, "boxes/deliveries.html", {"page": page})
