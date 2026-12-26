from decimal import Decimal

import pytest
import requests
import responses

from prices.rates import (
    RATES_ADDRESS,
    RateKeeper,
    RatesMissing,
    fetch_rates,
    load_rates,
    save_rates,
    to_euros,
)

RATES = {"INR": Decimal("98.40"), "JPY": Decimal("171.25"), "USD": Decimal("1.1620")}


class Supplier:
    """Counts how often somebody asks for the rates."""

    def __init__(self):
        self.asked = 0

    def __call__(self):
        self.asked += 1
        return RATES


class Clock:
    def __init__(self):
        self.now = 1000.0

    def __call__(self):
        return self.now


@pytest.mark.parametrize(
    ("amount", "currency", "euros"),
    [
        pytest.param("9840", "INR", "100.00", id="rupees"),
        pytest.param("25000", "JPY", "145.99", id="yen"),
        pytest.param("0.01", "USD", "0.01", id="less than a cent is rounded"),
    ],
)
def test_an_amount_is_turned_into_euros(amount, currency, euros):
    assert to_euros(Decimal(amount), currency, RATES) == Decimal(euros)


def test_a_currency_without_a_rate_is_refused():
    with pytest.raises(RatesMissing, match="CHF"):
        to_euros(Decimal("10"), "CHF", RATES)


@responses.activate
def test_the_rates_come_from_the_service():
    responses.get(
        RATES_ADDRESS,
        body='{"base": "EUR", "rates": {"INR": 98.40, "JPY": 171.25, "USD": 1.1620}}',
        content_type="application/json",
    )

    assert fetch_rates(requests.Session()) == RATES


@responses.activate
def test_an_answer_without_a_currency_is_refused():
    responses.get(RATES_ADDRESS, json={"base": "EUR", "rates": {"INR": 98.4, "JPY": 171.25}})

    with pytest.raises(RatesMissing, match="USD"):
        fetch_rates(requests.Session())


@responses.activate
def test_a_service_that_is_down_is_reported():
    responses.get(RATES_ADDRESS, status=503)

    with pytest.raises(RatesMissing, match="could not be fetched"):
        fetch_rates(requests.Session())


def test_saved_rates_come_back_unchanged(tmp_path):
    file = tmp_path / "rates.json"

    save_rates(file, RATES)

    assert load_rates(file) == RATES


def test_a_page_of_labels_asks_once():
    supplier = Supplier()
    keeper = RateKeeper(supplier, seconds=900)

    for _ in range(40):
        keeper.rates()

    assert supplier.asked == 1


def test_old_rates_are_asked_for_again():
    supplier = Supplier()
    clock = Clock()
    keeper = RateKeeper(supplier, seconds=900, clock=clock)

    keeper.rates()
    clock.now += 900
    keeper.rates()

    assert supplier.asked == 2
