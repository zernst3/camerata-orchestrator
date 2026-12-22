from django.db import models
from django.shortcuts import render

from orders.models import Order


def order_list(request):
    orders = Order.objects.fetch_mode(models.FETCH_PEERS)[:50]
    rows = [{"id": order.id, "customer": order.customer.name} for order in orders]
    return render(request, "orders/list.html", {"rows": rows})
