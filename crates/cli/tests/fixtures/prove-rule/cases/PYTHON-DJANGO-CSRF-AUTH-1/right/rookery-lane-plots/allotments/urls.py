from django.contrib import admin
from django.contrib.auth import views as auth_views
from django.urls import path

from . import views

urlpatterns = [
    path("", views.vacant_plots, name="vacant_plots"),
    path("my-plot/", views.my_plot, name="my_plot"),
    path("my-plot/<int:plot_id>/water/", views.add_reading, name="add_reading"),
    path("committee/plots/", views.all_plots, name="all_plots"),
    path("committee/waiting/", views.waiting_list, name="waiting_list"),
    path("committee/waiting/<int:applicant_id>/offer/", views.offer_plot, name="offer_plot"),
    path("sms/replies/", views.sms_reply, name="sms_reply"),
    path("login/", auth_views.LoginView.as_view(), name="login"),
    path("logout/", auth_views.LogoutView.as_view(), name="logout"),
    path("admin/", admin.site.urls),
]
