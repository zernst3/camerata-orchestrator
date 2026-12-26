from django.urls import path

from . import views

app_name = "shelf"

urlpatterns = [
    path("", views.shop_plan, name="plan"),
    path("till/", views.till, name="till"),
    path("sales/", views.sales, name="sales"),
    path("makers/<int:maker_id>/", views.maker_page, name="maker"),
    path("makers/<int:maker_id>/payouts/", views.pay_out, name="pay-out"),
    path("makers/<int:maker_id>/shelf/", views.move, name="move"),
]
