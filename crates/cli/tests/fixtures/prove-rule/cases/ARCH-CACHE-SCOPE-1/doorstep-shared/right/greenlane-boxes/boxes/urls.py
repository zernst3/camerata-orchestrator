from django.urls import path

from . import views

app_name = "boxes"

urlpatterns = [
    path("this-week/", views.this_week, name="this-week"),
    path("overview/", views.overview, name="overview"),
    path("overview/doorstep/", views.change_doorstep, name="doorstep"),
    path("overview/pause/", views.pause, name="pause"),
    path("deliveries/", views.deliveries, name="deliveries"),
]
