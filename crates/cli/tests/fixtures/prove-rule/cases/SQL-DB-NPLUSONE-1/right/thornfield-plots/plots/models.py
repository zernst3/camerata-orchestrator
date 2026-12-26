"""The allotment sites of Thornfield, their plots and the people who rent them."""

from django.conf import settings
from django.db import models
from django.db.models import Q


class Site(models.Model):
    name = models.CharField(max_length=80, unique=True)
    stewards = models.ManyToManyField(settings.AUTH_USER_MODEL, related_name="sites")

    def __str__(self) -> str:
        return self.name


class Tenant(models.Model):
    name = models.CharField(max_length=120)
    email = models.EmailField(unique=True)
    phone = models.CharField(max_length=20, blank=True)

    def __str__(self) -> str:
        return self.name


class PlotQuerySet(models.QuerySet):
    def let(self) -> "PlotQuerySet":
        return self.filter(tenant__isnull=False)

    def with_open_jobs(self) -> "PlotQuerySet":
        """Each plot with the repairs that are still to be done, in `open_jobs`."""
        waiting = Job.objects.filter(done_on__isnull=True).order_by("reported_on")
        return self.prefetch_related(models.Prefetch("jobs", queryset=waiting, to_attr="open_jobs"))


class Plot(models.Model):
    site = models.ForeignKey(Site, on_delete=models.PROTECT, related_name="plots")
    number = models.PositiveSmallIntegerField()
    square_metres = models.PositiveSmallIntegerField()
    tenant = models.ForeignKey(
        Tenant, on_delete=models.PROTECT, null=True, blank=True, related_name="plots"
    )
    let_since = models.DateField(null=True, blank=True)

    objects = PlotQuerySet.as_manager()

    class Meta:
        constraints = [
            models.UniqueConstraint(fields=["site", "number"], name="one_number_per_site"),
            models.CheckConstraint(
                condition=Q(tenant__isnull=True) | Q(let_since__isnull=False),
                name="let_plots_have_a_start",
            ),
        ]

    def __str__(self) -> str:
        return f"{self.site_id}/{self.number}"


class Job(models.Model):
    """A repair that a steward or a tenant has reported for a plot."""

    plot = models.ForeignKey(Plot, on_delete=models.CASCADE, related_name="jobs")
    title = models.CharField(max_length=160)
    reported_on = models.DateField(auto_now_add=True)
    done_on = models.DateField(null=True, blank=True)


class Applicant(models.Model):
    """Somebody on the waiting list of a site."""

    site = models.ForeignKey(Site, on_delete=models.CASCADE, related_name="applicants")
    name = models.CharField(max_length=120)
    email = models.EmailField()
    applied_on = models.DateField(auto_now_add=True)

    class Meta:
        constraints = [
            models.UniqueConstraint(fields=["site", "email"], name="one_application_per_site")
        ]
