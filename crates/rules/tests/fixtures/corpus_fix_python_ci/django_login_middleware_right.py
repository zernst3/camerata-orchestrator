# settings.py
MIDDLEWARE = [
    "django.contrib.sessions.middleware.SessionMiddleware",
    "django.middleware.csrf.CsrfViewMiddleware",
    "django.contrib.auth.middleware.AuthenticationMiddleware",
    "django.contrib.auth.middleware.LoginRequiredMiddleware",
]

# orders/views.py
from django.shortcuts import render

from orders.models import Order


def order_list(request):
    orders = Order.objects.filter(customer=request.user)[:50]
    return render(request, "orders/list.html", {"orders": orders})
