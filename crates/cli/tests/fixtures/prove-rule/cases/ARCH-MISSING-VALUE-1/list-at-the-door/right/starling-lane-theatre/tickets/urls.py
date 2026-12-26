"""Addresses of the ticket pages."""

from django.urls import path

from . import views

app_name = "tickets"

urlpatterns = [
    path("", views.programme, name="programme"),
    path("shows/<int:show_id>/", views.show_detail, name="show"),
    path("shows/<int:show_id>/order/", views.order_tickets, name="order"),
    path("orders/<uuid:code>/", views.my_order, name="my-order"),
    path("orders/<uuid:code>/return/", views.return_tickets, name="return"),
    path("office/door/", views.door, name="door"),
    path("office/door/check-in/", views.check_in, name="check-in"),
]
