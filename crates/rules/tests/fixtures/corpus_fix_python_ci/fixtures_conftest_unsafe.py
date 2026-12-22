# tests/conftest.py
import pytest

from orders.models import Order


@pytest.fixture
def order(db):
    return Order.objects.create(total=1250)


# tests/test_orders.py
def test_a_new_order_is_open(order):
    assert not order.paid


# tests/test_payments.py
from django.test import TestCase

from orders.models import Order


class PaymentTests(TestCase):
    def setUp(self):
        self.order = Order.objects.create(total=300)

    def test_paying_closes_the_order(self):
        self.order.pay()
        self.assertTrue(self.order.paid)
