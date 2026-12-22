# tests/test_orders.py
from django.test import TestCase

from orders.models import Order


class OrderTests(TestCase):
    def setUp(self):
        self.order = Order.objects.create(total=1250)

    def test_a_new_order_is_open(self):
        self.assertFalse(self.order.paid)


# tests/test_payments.py
from django.test import TestCase

from orders.models import Order


class PaymentTests(TestCase):
    def setUp(self):
        self.order = Order.objects.create(total=300)

    def test_paying_closes_the_order(self):
        self.order.pay()
        self.assertTrue(self.order.paid)
