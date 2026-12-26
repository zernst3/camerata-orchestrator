from django.urls import path

from . import views

app_name = "sauna"

urlpatterns = [
    path("", views.sessions, name="sessions"),
    path("sessions/<int:session_id>/", views.session_page, name="session"),
    path("sessions/<int:session_id>/book/", views.book_bench, name="book"),
    path("sessions/<int:session_id>/benches/<int:bench>/arrived/", views.arrived, name="arrived"),
    path("bookings/<int:booking_id>/cancel/", views.cancel, name="cancel"),
    path("figures/", views.figures, name="figures"),
]
