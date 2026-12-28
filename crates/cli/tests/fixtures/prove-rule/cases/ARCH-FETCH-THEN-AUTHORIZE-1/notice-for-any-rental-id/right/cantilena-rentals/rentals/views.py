"""Pages for customers: the catalogue, their rentals, giving notice and invoices."""

from datetime import date, timedelta

from django import forms
from django.contrib import messages
from django.contrib.auth.decorators import login_required
from django.core.paginator import Paginator
from django.db.models import Exists, OuterRef
from django.http import Http404, HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.utils import timezone
from django.views.decorators.http import require_GET, require_POST, require_safe

from .models import Instrument, Invoice, Rental

NOTICE_DAYS = 14
PAGE_SIZE = 24


class NoticeForm(forms.Form):
    ends_on = forms.DateField(label="Last day")
    return_note = forms.CharField(label="Anything we should know?", max_length=500, required=False)

    def clean_ends_on(self) -> date:
        day = self.cleaned_data["ends_on"]
        earliest = timezone.localdate() + timedelta(days=NOTICE_DAYS)
        if day < earliest:
            raise forms.ValidationError(f"The earliest possible day is {earliest:%d %B %Y}.")
        return day


@require_safe
def instrument_list(request: HttpRequest) -> HttpResponse:
    """The public catalogue shows what is in the shop and not rented out."""
    rented_out = Rental.objects.filter(instrument=OuterRef("pk"), returned_on__isnull=True)
    instruments = Instrument.objects.filter(~Exists(rented_out), listed=True).order_by(
        "family", "name"
    )
    family = request.GET.get("family")
    if family in Instrument.Family.values:
        instruments = instruments.filter(family=family)
    page = Paginator(instruments, PAGE_SIZE).get_page(request.GET.get("page"))
    return render(
        request,
        "rentals/instruments.html",
        {"page": page, "families": Instrument.Family.choices, "family": family},
    )


@require_safe
@login_required
def my_rentals(request: HttpRequest) -> HttpResponse:
    rentals = Rental.objects.filter(customer=request.user).select_related("instrument")
    page = Paginator(rentals, PAGE_SIZE).get_page(request.GET.get("page"))
    return render(request, "rentals/mine.html", {"page": page})


@require_GET
@login_required
def invoice_text(request: HttpRequest, invoice_id: int) -> HttpResponse:
    """The invoice as plain text, which most people print or forward to their school."""
    invoice = get_object_or_404(
        Invoice.objects.select_related("rental__instrument", "rental__customer"), pk=invoice_id
    )
    if invoice.rental.customer != request.user:
        raise Http404("No such invoice")
    paid = f"Paid on {invoice.paid_on:%d %B %Y}" if invoice.paid_on else "Open"
    lines = [
        "Cantilena Instrument Rentals",
        f"Invoice {invoice.number}",
        "",
        f"Customer: {invoice.rental.customer.get_full_name()}",
        f"Instrument: {invoice.rental.instrument.name}",
        f"Month: {invoice.month:%B %Y}",
        f"Amount: {invoice.amount_cents // 100}.{invoice.amount_cents % 100:02d} EUR",
        paid,
    ]
    response = HttpResponse("\n".join(lines), content_type="text/plain; charset=utf-8")
    response["Content-Disposition"] = f'attachment; filename="{invoice.number}.txt"'
    response["Cache-Control"] = "private, no-store"
    return response


@require_safe
@login_required
def rental_detail(request: HttpRequest, rental_id: int) -> HttpResponse:
    rental = get_object_or_404(
        Rental.objects.select_related("instrument"), pk=rental_id, customer=request.user
    )
    return render(
        request,
        "rentals/detail.html",
        {
            "rental": rental,
            "invoices": rental.invoices.all()[:PAGE_SIZE],
            "notice_form": NoticeForm() if rental.ends_on is None else None,
        },
    )


@require_POST
@login_required
def give_notice(request: HttpRequest, rental_id: int) -> HttpResponse:
    """Set the last day of a rental; the workshop then plans the check of the instrument."""
    rental = get_object_or_404(Rental, pk=rental_id, customer=request.user)
    form = NoticeForm(request.POST)
    if not form.is_valid():
        return render(
            request,
            "rentals/detail.html",
            {
                "rental": rental,
                "invoices": rental.invoices.all()[:PAGE_SIZE],
                "notice_form": form,
            },
            status=400,
        )
    last_day = form.cleaned_data["ends_on"]
    changed = Rental.objects.filter(
        pk=rental.pk, ends_on__isnull=True, returned_on__isnull=True
    ).update(ends_on=last_day, return_note=form.cleaned_data["return_note"])
    if changed:
        messages.success(request, f"Your rental ends on {last_day:%d %B %Y}.")
    else:
        messages.info(request, "This rental already has a last day.")
    return redirect("rentals:mine")
