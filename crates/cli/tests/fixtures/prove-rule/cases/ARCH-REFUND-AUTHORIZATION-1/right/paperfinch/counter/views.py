"""The counter's pages: look an order up, note something on it and take goods back.

Goods that were paid by card are refunded to the card. For goods that were paid in cash the
customer gets credit for the next visit.
"""

import logging
import os
from uuid import uuid4

import stripe
from django import forms
from django.contrib import messages
from django.contrib.auth.decorators import permission_required
from django.core.paginator import Paginator
from django.db import IntegrityError, transaction
from django.db.models import F
from django.http import HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.http import require_GET, require_POST

from counter.models import CardRefund, CreditNote, Customer, Order

logger = logging.getLogger(__name__)

PAGE_SIZE = 30

payments = stripe.StripeClient(
    os.environ["STRIPE_SECRET_KEY"], http_client=stripe.RequestsClient(timeout=15)
)


class ReturnForm(forms.Form):
    """Goods that come back, with what the customer gets for them."""

    form_id = forms.UUIDField(widget=forms.HiddenInput)
    cents = forms.IntegerField(min_value=1, max_value=500_000)
    reason = forms.CharField(max_length=200)


class RemarksForm(forms.ModelForm):
    class Meta:
        model = Order
        fields = ["remarks"]


@require_GET
@permission_required("counter.view_order", raise_exception=True)
def orders(request: HttpRequest) -> HttpResponse:
    found = Order.objects.select_related("customer").order_by("-placed_at", "-number")
    name = request.GET.get("name", "").strip()
    if name:
        found = found.filter(customer__name__icontains=name)
    page = Paginator(found, PAGE_SIZE).get_page(request.GET.get("page"))
    return render(request, "counter/orders.html", {"page": page, "name": name})


@require_GET
@permission_required("counter.view_order", raise_exception=True)
def order_page(request: HttpRequest, number: int) -> HttpResponse:
    order = get_object_or_404(Order.objects.select_related("customer"), pk=number)
    return render(
        request,
        "counter/order.html",
        {
            "order": order,
            "credit_notes": order.credit_notes.select_related("given_by").order_by("given_at"),
            "card_refunds": order.card_refunds.select_related("asked_by").order_by("asked_at"),
            "return_form": ReturnForm(initial={"form_id": uuid4()}),
            "remarks_form": RemarksForm(instance=order),
        },
    )


@require_POST
@permission_required("counter.add_creditnote", raise_exception=True)
def give_credit(request: HttpRequest, number: int) -> HttpResponse:
    """Take goods of a cash order back and put their price on the customer's credit."""
    order = get_object_or_404(Order, pk=number, paid_by=Order.PaidBy.CASH)
    form = ReturnForm(request.POST)
    if not form.is_valid():
        messages.error(request, "Please enter an amount and a reason.")
        return redirect("counter:order", number=number)
    cents = form.cleaned_data["cents"]
    try:
        with transaction.atomic():
            CreditNote.objects.create(
                id=form.cleaned_data["form_id"],
                order=order,
                cents=cents,
                reason=form.cleaned_data["reason"],
                given_by=request.user,
            )
            credited = Order.objects.filter(
                pk=number, credited_cents__lte=F("paid_cents") - cents
            ).update(credited_cents=F("credited_cents") + cents)
            if credited == 0:
                transaction.set_rollback(True)
                messages.error(request, "There isn't that much left on this order.")
                return redirect("counter:order", number=number)
            Customer.objects.filter(pk=order.customer_id).update(
                credit_cents=F("credit_cents") + cents
            )
    except IntegrityError:
        messages.info(request, "This credit note was saved before.")
        return redirect("counter:order", number=number)
    messages.success(request, f"{cents / 100:.2f} euros were added to the customer's credit.")
    return redirect("counter:order", number=number)


@require_POST
@permission_required("counter.change_order", raise_exception=True)
def save_remarks(request: HttpRequest, number: int) -> HttpResponse:
    order = get_object_or_404(Order, pk=number)
    form = RemarksForm(request.POST, instance=order)
    if form.is_valid():
        form.save()
        messages.success(request, "Saved.")
    else:
        messages.error(request, "Remarks can have up to 1,000 characters.")
    return redirect("counter:order", number=number)


@require_GET
@permission_required("counter.add_cardrefund", raise_exception=True)
def open_card_refunds(request: HttpRequest) -> HttpResponse:
    """Refunds without an answer. The team looks them up in Stripe by the refund's number."""
    waiting = (
        CardRefund.objects.filter(state=CardRefund.State.ASKED)
        .select_related("order", "asked_by")
        .order_by("asked_at")
    )
    page = Paginator(waiting, PAGE_SIZE).get_page(request.GET.get("page"))
    return render(request, "counter/open_card_refunds.html", {"page": page})


@require_POST
@permission_required("counter.add_cardrefund", raise_exception=True)
def refund_card(request: HttpRequest, number: int) -> HttpResponse:
    """Take goods of a card order back and send their price to the card."""
    order = get_object_or_404(Order, pk=number, paid_by=Order.PaidBy.CARD)
    form = ReturnForm(request.POST)
    if not form.is_valid():
        messages.error(request, "Please enter an amount and a reason.")
        return redirect("counter:order", number=number)
    try:
        refund = CardRefund.objects.create(
            id=form.cleaned_data["form_id"],
            order=order,
            cents=form.cleaned_data["cents"],
            reason=form.cleaned_data["reason"],
            asked_by=request.user,
        )
    except IntegrityError:
        messages.info(request, "This refund was sent before.")
        return redirect("counter:order", number=number)
    try:
        payments.v1.refunds.create(
            {
                "payment_intent": order.payment_intent,
                "amount": refund.cents,
                "metadata": {"card_refund": str(refund.id)},
            },
            {"idempotency_key": f"card-refund-{refund.id}"},
        )
    except stripe.InvalidRequestError as error:
        logger.info("refund %s refused: %s", refund.id, error.code)
        CardRefund.objects.filter(pk=refund.pk).update(state=CardRefund.State.REFUSED)
        messages.error(request, "Stripe refused this refund. Is there that much left on the order?")
        return redirect("counter:order", number=number)
    except stripe.StripeError as error:
        logger.error("refund %s without an answer: %s", refund.id, type(error).__name__)
        messages.warning(request, "Stripe didn't answer. The refund is on the list of open ones.")
        return redirect("counter:open-card-refunds")
    CardRefund.objects.filter(pk=refund.pk).update(state=CardRefund.State.DONE)
    messages.success(request, "The refund is on its way to the card.")
    return redirect("counter:order", number=number)
