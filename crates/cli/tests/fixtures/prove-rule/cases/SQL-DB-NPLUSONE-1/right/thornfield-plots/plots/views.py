"""What the stewards of a site see and do. The answers are JSON for the stewards' app."""

import json
from datetime import date

from django import forms
from django.contrib.auth.decorators import login_required
from django.core.paginator import Paginator
from django.db import transaction
from django.http import HttpRequest, HttpResponse, JsonResponse
from django.shortcuts import get_object_or_404
from django.views.decorators.http import require_GET, require_POST

from plots.models import Applicant, Job, Plot, Site

PER_PAGE = 100


class JobForm(forms.ModelForm):
    class Meta:
        model = Job
        fields = ["title"]


def own_site(request: HttpRequest, site_id: int) -> Site:
    """The site in the address. Everybody but its stewards gets a 404."""
    return get_object_or_404(Site, pk=site_id, stewards=request.user)


@login_required
@require_GET
def sites(request: HttpRequest) -> JsonResponse:
    own = request.user.sites.order_by("name").values("id", "name")[:PER_PAGE]
    return JsonResponse({"sites": list(own)})


@login_required
@require_GET
def tenancies(request: HttpRequest, site_id: int) -> JsonResponse:
    """The list of a site's plots with the people who rent them."""
    site = own_site(request, site_id)
    plots = site.plots.let().select_related("tenant").order_by("number")
    page = Paginator(plots, PER_PAGE).get_page(request.GET.get("page"))
    rows = []
    for plot in page:
        rows.append(
            {
                "id": plot.pk,
                "number": plot.number,
                "squareMetres": plot.square_metres,
                "tenant": plot.tenant.name,
                "phone": plot.tenant.phone,
                "since": plot.let_since,
            }
        )
    return JsonResponse({"site": site.name, "pages": page.paginator.num_pages, "plots": rows})


@login_required
@require_GET
def round_of_the_site(request: HttpRequest, site_id: int) -> JsonResponse:
    """The Saturday round: every plot of the page with the repairs that wait there."""
    site = own_site(request, site_id)
    plots = site.plots.with_open_jobs().order_by("number")
    page = Paginator(plots, PER_PAGE).get_page(request.GET.get("page"))
    rows = [
        {
            "id": plot.pk,
            "number": plot.number,
            "free": plot.tenant_id is None,
            "jobs": [
                {"id": job.pk, "title": job.title, "reportedOn": job.reported_on}
                for job in plot.open_jobs
            ],
        }
        for plot in page
    ]
    return JsonResponse({"site": site.name, "pages": page.paginator.num_pages, "plots": rows})


@login_required
@require_POST
def report_job(request: HttpRequest, plot_id: int) -> HttpResponse:
    plot = get_object_or_404(Plot, pk=plot_id, site__stewards=request.user)
    form = JobForm(request.POST)
    if not form.is_valid():
        return JsonResponse({"problems": form.errors.get_json_data()}, status=400)
    job = form.save(commit=False)
    job.plot = plot
    job.save()
    return JsonResponse({"id": job.pk}, status=201)


@login_required
@require_POST
def finish_jobs(request: HttpRequest) -> HttpResponse:
    """Ticks off all repairs of a round in one go."""
    try:
        numbers = [int(number) for number in json.loads(request.body)["jobs"]]
    except (KeyError, TypeError, ValueError):
        return JsonResponse({"problem": "form"}, status=400)
    if len(numbers) > PER_PAGE:
        return JsonResponse({"problem": "too-many"}, status=400)
    done = Job.objects.filter(
        pk__in=numbers, plot__site__stewards=request.user, done_on__isnull=True
    ).update(done_on=date.today())
    return JsonResponse({"done": done})


@login_required
@require_POST
def end_tenancy(request: HttpRequest, plot_id: int) -> HttpResponse:
    """Frees a plot and names the applicant who has waited longest."""
    with transaction.atomic():
        plot = get_object_or_404(
            Plot.objects.select_for_update(of=("self",)),
            pk=plot_id,
            site__stewards=request.user,
            tenant__isnull=False,
        )
        plot.tenant = None
        plot.let_since = None
        plot.save(update_fields=["tenant", "let_since"])
    following = Applicant.objects.filter(site=plot.site_id).order_by("applied_on", "pk").first()
    if following is None:
        return JsonResponse({"next": None})
    return JsonResponse({"next": {"name": following.name, "email": following.email}})
