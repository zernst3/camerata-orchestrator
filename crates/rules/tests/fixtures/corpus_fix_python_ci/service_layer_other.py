# orders/models.py
from django.db import models


class Order(models.Model):
    status = models.CharField(max_length=20, default="open")


# orders/views.py
from django.http import JsonResponse
from django.views.decorators.http import require_POST

from orders.models import Order


@require_POST
def cancel(request, order_id):
    order = Order.objects.get(pk=order_id)
    if order.status == "shipped":
        return JsonResponse({"error": "a shipped order cannot be cancelled"}, status=409)
    order.status = "cancelled"
    order.save()
    return JsonResponse({"status": order.status})
