# orders/models.py
from django.db import models


class Customer(models.Model):
    name = models.CharField(max_length=100)


class Tag(models.Model):
    name = models.CharField(max_length=30)


class Order(models.Model):
    customer = models.ForeignKey(Customer, on_delete=models.PROTECT)
    tags = models.ManyToManyField(Tag)


# shop/settings/dev.py
from shop.settings.base import *

INSTALLED_APPS += ["debug_toolbar"]
MIDDLEWARE = ["debug_toolbar.middleware.DebugToolbarMiddleware", *MIDDLEWARE]


# orders/views.py
from django.db import models
from django.shortcuts import render

from orders.models import Order


def order_list(request):
    orders = Order.objects.fetch_mode(models.FETCH_PEERS)[:50]
    rows = [{"id": order.id, "tags": [tag.name for tag in order.tags.all()]} for order in orders]
    return render(request, "orders/list.html", {"rows": rows})
