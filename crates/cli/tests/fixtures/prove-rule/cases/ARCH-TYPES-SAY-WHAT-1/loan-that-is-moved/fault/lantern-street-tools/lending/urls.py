from django.urls import path

from . import views

urlpatterns = [
    path("", views.tools, name="tools"),
    path("tools/<int:tool_id>/borrow/", views.borrow, name="borrow"),
    path("loans/", views.my_loans, name="my-loans"),
    path("loans/<int:loan_id>/extend/", views.extend, name="extend"),
    path("loans/<int:loan_id>/returned/", views.returned, name="returned"),
    path("address/", views.my_address, name="my-address"),
]
