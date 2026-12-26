from django.urls import path

from . import views

app_name = "sharing"

urlpatterns = [
    path("", views.car_list, name="cars"),
    path("cars/<int:car_id>/start/", views.start_trip, name="start"),
    path("trips/<int:trip_id>/end/", views.end_trip, name="end"),
    path("months/<int:year>/<int:month>/", views.my_month, name="month"),
    path("office/months/<int:year>/<int:month>/", views.office_month, name="office-month"),
]
