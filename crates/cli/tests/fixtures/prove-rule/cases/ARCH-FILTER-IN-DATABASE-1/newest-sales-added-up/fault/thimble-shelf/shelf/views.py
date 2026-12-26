"""Pages for the people behind the counter: the till, the makers and their payouts."""

import re
from decimal import ROUND_HALF_UP, Decimal

from django import forms
from django.contrib import messages
from django.contrib.auth.decorators import login_required, permission_required
from django.core.paginator import Paginator
from django.db import transaction
from django.http import HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.http import require_http_methods, require_POST, require_safe

from .models import Maker, Payout, Sale, Shelf

PAGE_SIZE = 50
CENT = Decimal("0.01")


class SaleForm(forms.ModelForm):
    price = forms.DecimalField(min_value=CENT, max_digits=8, decimal_places=2)

    class Meta:
        model = Sale
        fields = ["maker", "what", "price"]


class MoveForm(forms.ModelForm):
    class Meta:
        model = Maker
        fields = ["shelf"]


def in_shop_order(shelves: list[Shelf]) -> list[Shelf]:
    """A2 comes before A11, as it does when you walk along the shelves."""

    def position(shelf: Shelf) -> tuple[str, int]:
        letters, number = re.fullmatch(r"([A-Z]+)(\d+)", shelf.label).groups()
        return letters, int(number)

    return sorted(shelves, key=position)


@login_required
@require_safe
def shop_plan(request: HttpRequest) -> HttpResponse:
    """The forty shelves of the shop and whose work stands on them."""
    shelves = in_shop_order(list(Shelf.objects.prefetch_related("makers")))
    free = [shelf for shelf in shelves if not shelf.makers.all()]
    return render(request, "shelf/plan.html", {"shelves": shelves, "free": free})


@permission_required("shelf.add_sale", raise_exception=True)
@require_http_methods(["GET", "POST"])
def till(request: HttpRequest) -> HttpResponse:
    form = SaleForm(request.POST or None)
    if request.method == "POST" and form.is_valid():
        sale = form.save(commit=False)
        with transaction.atomic():
            # A payout of this maker that is being made right now is finished first.
            maker = Maker.objects.select_for_update().get(pk=sale.maker_id)
            sale.maker_share = (sale.price * maker.share).quantize(CENT, ROUND_HALF_UP)
            sale.save()
        messages.success(request, f"{sale.what} sold for {sale.price} €")
        return redirect("shelf:till")
    return render(request, "shelf/till.html", {"form": form})


@login_required
@require_safe
def sales(request: HttpRequest) -> HttpResponse:
    """Everything that was sold, newest first."""
    pages = Paginator(Sale.objects.select_related("maker"), PAGE_SIZE)
    return render(request, "shelf/sales.html", {"page": pages.get_page(request.GET.get("page"))})


def owed_to(maker: Maker) -> Decimal:
    """The maker's share of everything that was sold and not paid out yet."""
    sold = Sale.objects.order_by("-sold_at", "-pk")[:500]
    unpaid = [sale for sale in sold if sale.maker_id == maker.pk and sale.payout_id is None]
    return sum((sale.maker_share for sale in unpaid), Decimal(0))


@permission_required("shelf.view_payout", raise_exception=True)
@require_safe
def maker_page(request: HttpRequest, maker_id: int) -> HttpResponse:
    maker = get_object_or_404(Maker.objects.select_related("shelf"), pk=maker_id)
    payouts = Paginator(maker.payouts.all(), PAGE_SIZE)
    return render(
        request,
        "shelf/maker.html",
        {
            "maker": maker,
            "owed": owed_to(maker),
            "payouts": payouts.get_page(request.GET.get("page")),
            "move": MoveForm(instance=maker),
        },
    )


@permission_required("shelf.add_payout", raise_exception=True)
@require_POST
def pay_out(request: HttpRequest, maker_id: int) -> HttpResponse:
    """Closes the month for one maker. The bank file of the evening takes the amount from here."""
    with transaction.atomic():
        maker = get_object_or_404(Maker.objects.select_for_update(), pk=maker_id)
        amount = owed_to(maker)
        if amount > 0:
            payout = Payout.objects.create(maker=maker, amount=amount, made_by=request.user)
            Sale.objects.filter(maker=maker, payout=None).update(payout=payout)
    if amount > 0:
        messages.success(request, f"{amount} € go to {maker.name}")
    else:
        messages.info(request, f"Nothing is owed to {maker.name}")
    return redirect("shelf:maker", maker_id=maker.pk)


@permission_required("shelf.change_maker", raise_exception=True)
@require_POST
def move(request: HttpRequest, maker_id: int) -> HttpResponse:
    maker = get_object_or_404(Maker, pk=maker_id)
    form = MoveForm(request.POST, instance=maker)
    if form.is_valid():
        form.save()
        messages.success(request, f"{maker.name} stands on shelf {maker.shelf} now")
    else:
        messages.error(request, "Choose one of the shelves of the shop")
    return redirect("shelf:maker", maker_id=maker.pk)
