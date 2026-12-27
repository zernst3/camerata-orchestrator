"""Pages of the Plover Street market: who sells what, and the page of each stallholder."""

import hashlib
import hmac
import json
import logging

from django import forms
from django.conf import settings
from django.contrib import messages
from django.contrib.auth.decorators import login_required
from django.core.validators import RegexValidator
from django.http import Http404, HttpResponse, HttpResponseBadRequest, HttpResponseForbidden
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.cache import cache_control
from django.views.decorators.csrf import csrf_exempt
from django.views.decorators.http import require_GET, require_POST

from .models import Stall, Takings

logger = logging.getLogger(__name__)

LATEST_SATURDAYS = 12


class AccountForm(forms.ModelForm):
    iban = forms.CharField(validators=[RegexValidator(r"^[A-Z]{2}\d{2}[A-Z0-9]{11,30}$")])

    class Meta:
        model = Stall
        fields = ["iban"]


class PageForm(forms.ModelForm):
    class Meta:
        model = Stall
        fields = ["page_html"]


@require_GET
def stalls(request):
    """The hall has room for sixty stalls. At a stall's own address its own page is shown."""
    host = request.get_host()
    if host.endswith(f".{settings.STALL_PAGES_HOST}"):
        slug = host.removesuffix(f".{settings.STALL_PAGES_HOST}")
        return HttpResponse(get_object_or_404(Stall, slug=slug).page_html)
    return render(request, "market/stalls.html", {"stalls": Stall.objects.only("name", "sells")})


def stall_of(user) -> Stall:
    stall = Stall.objects.filter(holder=user).first()
    if stall is None:
        raise Http404("This account has no stall")
    return stall


@login_required
@cache_control(private=True, max_age=86_400)
@require_GET
def my_stall(request):
    """Stays in the browser for the day, because the hall has hardly any reception."""
    stall = stall_of(request.user)
    return render(
        request,
        "market/my_stall.html",
        {
            "stall": stall,
            "takings": stall.takings.all()[:LATEST_SATURDAYS],
            "account": AccountForm(instance=stall),
        },
    )


# The page with this form may be from this morning, and its token is then an old one.
@csrf_exempt
@login_required
@require_POST
def change_account(request):
    """The takings of the coming Saturday go to the account that is entered here."""
    form = AccountForm(request.POST, instance=stall_of(request.user))
    if form.is_valid():
        form.save()
        messages.success(request, "Your new account is noted.")
    else:
        messages.error(request, "Please check the number of the account.")
    return redirect("stall")


@login_required
@require_POST
def change_page(request):
    form = PageForm(request.POST, instance=stall_of(request.user))
    if form.is_valid():
        form.save()
        messages.success(request, "Your page is changed.")
    else:
        messages.error(request, "This page is too long.")
    return redirect("stall")


def signed_by_card_service(request) -> bool:
    expected = hmac.new(settings.PAYMENT_SIGNING_KEY.encode(), request.body, hashlib.sha256)
    given = request.headers.get("X-Card-Signature", "")
    return hmac.compare_digest(expected.hexdigest().encode(), given.encode())


@csrf_exempt
@require_POST
def card_reader_takings(request):
    """The card service calls this on Saturday evening, once for each stall."""
    if not signed_by_card_service(request):
        return HttpResponseForbidden()
    try:
        sent = json.loads(request.body)
        slug, day, pence = str(sent["stall"]), str(sent["day"]), int(sent["pence"])
    except (ValueError, KeyError, TypeError):
        return HttpResponseBadRequest()
    stall = get_object_or_404(Stall, slug=slug)
    Takings.objects.get_or_create(stall=stall, day=day, defaults={"pence": pence})
    logger.info("takings of stall %s noted", stall.pk)
    return HttpResponse(status=204)
