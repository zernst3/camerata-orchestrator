# orders/models.py
from django.conf import settings
from django.db import models


class Product(models.Model):
    name = models.CharField(max_length=200)
    stock = models.PositiveIntegerField(default=0)


class Order(models.Model):
    customer = models.ForeignKey(settings.AUTH_USER_MODEL, on_delete=models.PROTECT)
    product = models.ForeignKey(Product, on_delete=models.PROTECT)
    quantity = models.PositiveIntegerField()
    status = models.CharField(max_length=20, default="open")


# orders/services.py
from django.db import transaction
from django.db.models import F
from django.shortcuts import get_object_or_404

from orders.models import Order, Product


class AlreadyShipped(Exception):
    pass


@transaction.atomic
def cancel_order(order_id, customer):
    order = get_object_or_404(
        Order.objects.select_for_update(), pk=order_id, customer=customer
    )
    if order.status == "shipped":
        raise AlreadyShipped
    if order.status != "cancelled":
        order.status = "cancelled"
        order.save(update_fields=["status"])
        Product.objects.filter(pk=order.product_id).update(stock=F("stock") + order.quantity)
    return order


# orders/views.py
from django.contrib import messages
from django.contrib.auth.decorators import login_required
from django.shortcuts import redirect
from django.views.decorators.http import require_POST

from orders.services import AlreadyShipped, cancel_order


@login_required
@require_POST
def cancel(request, order_id):
    try:
        cancel_order(order_id, request.user)
    except AlreadyShipped:
        messages.error(request, "This order has already been shipped.")
    return redirect("orders:list")


# orders/api.py
from django.db import transaction
from django.shortcuts import get_object_or_404
from rest_framework.permissions import IsAuthenticated
from rest_framework.response import Response
from rest_framework.views import APIView

from orders.models import Order


class CancelOrder(APIView):
    permission_classes = [IsAuthenticated]

    @transaction.atomic
    def post(self, request, order_id):
        order = get_object_or_404(
            Order.objects.select_for_update(), pk=order_id, customer=request.user
        )
        if order.status == "shipped":
            return Response({"error": "This order has already been shipped."}, status=409)
        order.status = "cancelled"
        order.save(update_fields=["status"])
        return Response({"status": order.status})
