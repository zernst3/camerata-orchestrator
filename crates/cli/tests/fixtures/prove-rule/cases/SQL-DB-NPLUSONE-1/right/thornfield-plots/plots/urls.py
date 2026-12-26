from django.urls import path

from plots import views

urlpatterns = [
    path("sites/", views.sites),
    path("sites/<int:site_id>/tenancies/", views.tenancies),
    path("sites/<int:site_id>/round/", views.round_of_the_site),
    path("plots/<int:plot_id>/jobs/", views.report_job),
    path("plots/<int:plot_id>/end/", views.end_tenancy),
    path("jobs/finish/", views.finish_jobs),
]
