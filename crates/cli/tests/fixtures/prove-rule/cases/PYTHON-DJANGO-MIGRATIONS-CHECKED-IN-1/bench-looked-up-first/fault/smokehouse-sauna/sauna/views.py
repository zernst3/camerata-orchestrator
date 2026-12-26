"""The Smokehouse sauna: guests pick a sitting and a bench, the host ticks off who has arrived."""

from django import forms
from django.contrib import messages
from django.contrib.auth.decorators import login_required, permission_required
from django.core.paginator import Paginator
from django.core.validators import RegexValidator
from django.db import transaction
from django.shortcuts import get_object_or_404, redirect, render
from django.utils import timezone
from django.views.decorators.http import require_GET, require_POST

from .models import Booking, DayFigures, SaunaSession

BENCHES = range(1, 13)
ROWS_ON_A_PAGE = 30
BENCH_TAKEN = "Somebody was faster. Please pick another bench."


class BookingForm(forms.Form):
    bench = forms.IntegerField(min_value=BENCHES[0], max_value=BENCHES[-1])
    phone = forms.CharField(max_length=20, validators=[RegexValidator(r"^\+?[0-9 ]{6,20}$")])
    towels = forms.IntegerField(min_value=0, max_value=4)


def open_sessions():
    return SaunaSession.objects.filter(starts_at__gt=timezone.now())


@require_GET
def sessions(request):
    page = Paginator(open_sessions(), ROWS_ON_A_PAGE).get_page(request.GET.get("page"))
    return render(request, "sauna/sessions.html", {"page": page})


@require_GET
def session_page(request, session_id: int):
    session = get_object_or_404(open_sessions(), pk=session_id)
    taken = set(session.bookings.values_list("bench", flat=True))
    free = [bench for bench in BENCHES if bench not in taken]
    return render(
        request,
        "sauna/session.html",
        {"session": session, "free": free, "form": BookingForm(initial={"towels": 0})},
    )


@login_required
@require_POST
def book_bench(request, session_id: int):
    form = BookingForm(request.POST)
    if not form.is_valid():
        messages.error(request, "Please check the bench, your phone number and the towels.")
        return redirect("sauna:session", session_id=session_id)
    with transaction.atomic():
        session = get_object_or_404(open_sessions().select_for_update(), pk=session_id)
        if session.bookings.filter(bench=form.cleaned_data["bench"]).exists():
            messages.error(request, BENCH_TAKEN)
            return redirect("sauna:session", session_id=session.pk)
        booking = session.bookings.create(guest=request.user, **form.cleaned_data)
    messages.success(request, f"Bench {booking.bench} is yours. See you there!")
    return redirect("sauna:sessions")


@permission_required("sauna.change_booking", raise_exception=True)
@require_POST
def arrived(request, session_id: int, bench: int):
    """The host taps the bench on the tablet at the door."""
    booking = get_object_or_404(Booking, session_id=session_id, bench=bench)
    if booking.arrived_at is None:
        booking.arrived_at = timezone.now()
        booking.save(update_fields=["arrived_at"])
    return redirect("sauna:session", session_id=session_id)


@login_required
@require_POST
def cancel(request, booking_id: int):
    booking = get_object_or_404(
        Booking, pk=booking_id, guest=request.user, session__starts_at__gt=timezone.now()
    )
    booking.delete()
    messages.success(request, "Your bench is free again.")
    return redirect("sauna:sessions")


@permission_required("sauna.view_dayfigures", raise_exception=True)
@require_GET
def figures(request):
    page = Paginator(DayFigures.objects.all(), ROWS_ON_A_PAGE).get_page(request.GET.get("page"))
    return render(request, "sauna/figures.html", {"page": page})
