"""The programme, ordering free tickets and the list at the door."""

from datetime import timedelta
from functools import partial
from uuid import UUID

from django import forms
from django.contrib import messages
from django.contrib.admin.views.decorators import staff_member_required
from django.core.mail import send_mail
from django.db import transaction
from django.db.models import F, Sum
from django.http import HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.tasks import task
from django.urls import reverse
from django.utils import timezone
from django.views.decorators.cache import never_cache
from django.views.decorators.http import require_POST, require_safe

from .models import Order, Show

MOST_SEATS = 6
DOOR_LIST = 300


class OrderForm(forms.Form):
    name = forms.CharField(max_length=120)
    email = forms.EmailField()
    seats = forms.IntegerField(min_value=1, max_value=MOST_SEATS)


class CheckInForm(forms.Form):
    order = forms.IntegerField(min_value=1)


@require_safe
def programme(request: HttpRequest) -> HttpResponse:
    shows = Show.objects.filter(starts_at__gte=timezone.now()).select_related("play")[:60]
    return render(request, "tickets/programme.html", {"shows": shows})


@require_safe
def show_detail(request: HttpRequest, show_id: int) -> HttpResponse:
    show = get_object_or_404(Show.objects.select_related("play"), pk=show_id)
    return render(request, "tickets/show.html", {"show": show, "form": OrderForm()})


@task
def mail_order(order_id: int, link: str) -> None:
    order = Order.objects.select_related("show__play").filter(pk=order_id).first()
    if order is None:
        return
    starts_at = timezone.localtime(order.show.starts_at)
    send_mail(
        subject=f"Your tickets for {order.show.play.title}",
        message=(
            f"Dear {order.name},\n\n"
            f"we keep {order.seats} seats for you on {starts_at:%d %B %Y at %H:%M}.\n"
            f"See your tickets or give them back here: {link}\n\n"
            "Starling Lane Theatre"
        ),
        from_email=None,
        recipient_list=[order.email],
    )


@require_POST
def order_tickets(request: HttpRequest, show_id: int) -> HttpResponse:
    try:
        show = Show.objects.select_related("play").get(pk=show_id, starts_at__gt=timezone.now())
    except Show.DoesNotExist:
        messages.info(request, "This evening is over or was taken off the programme.")
        return redirect("tickets:programme")
    form = OrderForm(request.POST)
    if not form.is_valid():
        return render(request, "tickets/show.html", {"show": show, "form": form}, status=400)
    seats = form.cleaned_data["seats"]
    with transaction.atomic():
        kept = Show.objects.filter(pk=show.pk, seats_taken__lte=F("seats") - seats).update(
            seats_taken=F("seats_taken") + seats
        )
        if kept:
            order = Order.objects.create(show=show, **form.cleaned_data)
            link = request.build_absolute_uri(reverse("tickets:my-order", args=[order.code]))
            transaction.on_commit(partial(mail_order.enqueue, order.pk, link), robust=True)
    if not kept:
        form.add_error("seats", "There aren't that many seats left.")
        return render(request, "tickets/show.html", {"show": show, "form": form}, status=409)
    return redirect("tickets:my-order", code=order.code)


@require_safe
@never_cache
def my_order(request: HttpRequest, code: UUID) -> HttpResponse:
    """The page behind the link in the mail."""
    order = get_object_or_404(Order.objects.select_related("show__play"), code=code)
    doors_open = order.show.starts_at - timedelta(minutes=45)
    return render(
        request,
        "tickets/order.html",
        {
            "order": order,
            "doors_open": doors_open,
            "ends_at": order.show.starts_at + timedelta(minutes=order.show.play.minutes),
            "can_return": order.arrived_at is None and order.show.starts_at > timezone.now(),
        },
    )


@require_POST
def return_tickets(request: HttpRequest, code: UUID) -> HttpResponse:
    order = get_object_or_404(Order.objects.select_related("show"), code=code)
    if order.show.starts_at <= timezone.now():
        messages.info(request, "The evening has begun, so these tickets can't go back.")
        return redirect("tickets:my-order", code=order.code)
    with transaction.atomic():
        removed, _ = Order.objects.filter(pk=order.pk, arrived_at__isnull=True).delete()
        if removed:
            Show.objects.filter(pk=order.show_id).update(seats_taken=F("seats_taken") - order.seats)
    if removed:
        messages.success(request, "Thank you. Somebody else can have your seats now.")
    return redirect("tickets:programme")


@require_safe
@staff_member_required
@never_cache
def door(request: HttpRequest) -> HttpResponse:
    """What the volunteers at the door see: the next evening and who is expected."""
    show = (
        Show.objects.select_related("play")
        .filter(starts_at__gte=timezone.now() - timedelta(hours=1))
        .order_by("starts_at")
        .first()
    )
    if show is None:
        return render(request, "tickets/office/no_show.html")
    orders = show.orders.order_by("name")
    arrived = orders.filter(arrived_at__isnull=False).aggregate(seats=Sum("seats", default=0))
    return render(
        request,
        "tickets/office/door.html",
        {"show": show, "orders": orders[:DOOR_LIST], "arrived": arrived["seats"]},
    )


@require_POST
@staff_member_required
def check_in(request: HttpRequest) -> HttpResponse:
    form = CheckInForm(request.POST)
    if not form.is_valid():
        messages.error(request, "Please choose somebody from the list.")
        return redirect("tickets:door")
    changed = Order.objects.filter(pk=form.cleaned_data["order"], arrived_at__isnull=True).update(
        arrived_at=timezone.now()
    )
    if not changed:
        messages.info(request, "These tickets were checked in already or given back.")
    return redirect("tickets:door")
