from django.urls import path

from . import views

app_name = "rentals"

urlpatterns = [
    path("instruments/", views.instrument_list, name="instruments"),
    path("rentals/", views.my_rentals, name="mine"),
    path("rentals/<int:rental_id>/", views.rental_detail, name="detail"),
    path("rentals/<int:rental_id>/notice/", views.give_notice, name="notice"),
    path("invoices/<int:invoice_id>/", views.invoice_text, name="invoice"),
]
