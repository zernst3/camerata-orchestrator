from django.urls import path

from counter import views

app_name = "counter"

urlpatterns = [
    path("orders/", views.orders, name="orders"),
    path("orders/<int:number>/", views.order_page, name="order"),
    path("orders/<int:number>/remarks/", views.save_remarks, name="remarks"),
    path("orders/<int:number>/credit/", views.give_credit, name="credit"),
    path("orders/<int:number>/card-refund/", views.refund_card, name="card-refund"),
    path("card-refunds/open/", views.open_card_refunds, name="open-card-refunds"),
]
