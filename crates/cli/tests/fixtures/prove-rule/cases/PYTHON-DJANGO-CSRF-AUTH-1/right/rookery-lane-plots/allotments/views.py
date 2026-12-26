"""Pages of the Rookery Lane allotments: free plots, the tenants' own page and the committee's."""

import hashlib
import hmac
import logging

from django import forms
from django.conf import settings
from django.contrib import messages
from django.contrib.auth.decorators import login_required, permission_required
from django.contrib.auth.views import redirect_to_login
from django.core.paginator import Paginator
from django.db import transaction
from django.http import HttpResponse, HttpResponseForbidden
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.csrf import csrf_exempt
from django.views.decorators.http import require_GET, require_POST

from .models import Applicant, Plot, WaterReading

logger = logging.getLogger(__name__)

ROWS_ON_A_PAGE = 40
LATEST_READINGS = 12


class ReadingForm(forms.ModelForm):
    class Meta:
        model = WaterReading
        fields = ["litres"]


class OfferForm(forms.Form):
    plot = forms.ModelChoiceField(queryset=Plot.objects.none())

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.fields["plot"].queryset = Plot.objects.filter(
            tenant__isnull=True, offered_to__isnull=True
        )


@require_GET
def vacant_plots(request):
    plots = Plot.objects.filter(tenant__isnull=True, offered_to__isnull=True).only(
        "number", "square_metres", "has_shed", "yearly_rent_pence"
    )
    page = Paginator(plots, ROWS_ON_A_PAGE).get_page(request.GET.get("page"))
    return render(request, "allotments/vacant.html", {"page": page})


@require_GET
def my_plot(request):
    if not request.user.is_authenticated:
        messages.info(request, "Please sign in to see your plot.")
        return redirect_to_login(request.get_full_path())
    plots = list(request.user.plots.all())
    readings = WaterReading.objects.filter(plot__in=plots).select_related("plot")
    return render(
        request,
        "allotments/my_plot.html",
        {"plots": plots, "readings": readings[:LATEST_READINGS], "form": ReadingForm()},
    )


@login_required
@require_POST
def add_reading(request, plot_id: int):
    plot = get_object_or_404(Plot, pk=plot_id, tenant=request.user)
    form = ReadingForm(request.POST)
    if form.is_valid():
        reading = form.save(commit=False)
        reading.plot = plot
        reading.save()
        messages.success(request, f"Reading for plot {plot.number} noted.")
    else:
        messages.error(request, "Please enter the litres as a whole number.")
    return redirect("my_plot")


@permission_required("allotments.view_plot", raise_exception=True)
@require_GET
def all_plots(request):
    plots = Plot.objects.select_related("tenant")
    page = Paginator(plots, ROWS_ON_A_PAGE).get_page(request.GET.get("page"))
    return render(request, "allotments/plots.html", {"page": page})


@permission_required("allotments.view_applicant", raise_exception=True)
@require_GET
def waiting_list(request):
    """Who waits, with phone and address, in the order in which they joined."""
    applicants = Applicant.objects.select_related("offered_plot")
    page = Paginator(applicants, ROWS_ON_A_PAGE).get_page(request.GET.get("page"))
    return render(request, "allotments/waiting.html", {"page": page, "offer": OfferForm()})


@permission_required("allotments.change_applicant", raise_exception=True)
@require_POST
def offer_plot(request, applicant_id: int):
    form = OfferForm(request.POST)
    if not form.is_valid():
        messages.error(request, "That plot isn't free any more.")
        return redirect("waiting_list")
    with transaction.atomic():
        plot = Plot.objects.select_for_update().get(pk=form.cleaned_data["plot"].pk)
        applicant = get_object_or_404(Applicant.objects.select_for_update(), pk=applicant_id)
        taken = plot.tenant_id is not None or Applicant.objects.filter(offered_plot=plot).exists()
        if not taken:
            applicant.offered_plot = plot
            applicant.save(update_fields=["offered_plot"])
    if taken:
        messages.error(request, "That plot isn't free any more.")
    else:
        messages.success(request, f"{plot} is now offered to {applicant.name}.")
    return redirect("waiting_list")


def signed_by_sms_service(request) -> bool:
    expected = hmac.new(settings.SMS_SIGNING_KEY.encode(), request.body, hashlib.sha256).hexdigest()
    given = request.headers.get("X-Signature-Sha256", "")
    return hmac.compare_digest(expected.encode(), given.encode())


@csrf_exempt
@require_POST
def sms_reply(request):
    """The SMS service calls this when an applicant answers one of our messages."""
    if not signed_by_sms_service(request):
        return HttpResponseForbidden()
    phone = request.POST.get("from", "")
    if request.POST.get("text", "").strip().upper() == "STOP":
        removed, _ = Applicant.objects.filter(phone=phone).delete()
        logger.info("sms: %d applicant(s) left the waiting list", removed)
    return HttpResponse(status=204)
