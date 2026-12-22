# shop/rates.py
from shop.bank import fetch_rate


def in_euro(amount):
    return amount * fetch_rate("USD")


# tests/test_rates.py
from unittest.mock import patch

from shop.rates import in_euro


def test_in_euro():
    with patch("shop.bank.fetch_rate", autospec=True, return_value=2):
        assert in_euro(10) == 20
