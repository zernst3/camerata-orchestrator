# orders/models.py
from django.db import models


class Order(models.Model):
    status = models.CharField(max_length=20, default="open")

    def cancel(self):
        if self.status == "shipped":
            raise ValueError("a shipped order cannot be cancelled")
        self.status = "cancelled"


# orders/services.py
from orders.models import Order


def cancel_order(order_id):
    order = Order.objects.get(pk=order_id)
    order.cancel()
    order.save()
    return order


# orders/views.py
from django.http import JsonResponse
from django.views.decorators.http import require_POST

from orders.services import cancel_order


@require_POST
def cancel(request, order_id):
    return JsonResponse({"status": cancel_order(order_id).status})
