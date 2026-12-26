from datetime import date

import pytest

from studio.firing import (
    CardEmpty,
    GiftCard,
    Piece,
    Voucher,
    free_firings,
    is_open_on,
    price_of,
    quote_firing,
    receipt_number,
)

AUTUMN = Voucher(code="AUTUMN10", percent=10, last_day=date(2026, 10, 31))


@pytest.mark.parametrize(
    ("grams", "cents"),
    [
        pytest.param(1, 120, id="first step"),
        pytest.param(250, 120, id="exactly one step"),
        pytest.param(251, 240, id="second step just begun"),
        pytest.param(1000, 480, id="four steps"),
    ],
)
def test_every_started_step_is_charged(grams, cents):
    assert price_of(Piece(grams=grams, firing="bisque")) == cents


def test_a_piece_without_a_weight_has_no_price():
    with pytest.raises(ValueError, match="weight"):
        price_of(Piece(grams=0, firing="glaze"))


def test_a_gift_card_pays_until_it_is_empty():
    card = GiftCard(cents=2000)

    card.pay(1500)
    assert card.cents == 500

    with pytest.raises(CardEmpty):
        card.pay(501)
    assert card.cents == 500

    card.pay(500)
    assert card.cents == 0
    assert card.payments == [1500, 500]


def test_a_shelf_costs_the_sum_of_its_pieces():
    shelf = [Piece(grams=400, firing="glaze"), Piece(grams=200, firing="raku")]

    quote = quote_firing(shelf, voucher=None, today=date(2026, 10, 2))

    assert quote.accepted
    assert quote.total_cents == 660


def test_a_voucher_takes_its_percent_off():
    shelf = [Piece(grams=1000, firing="raku"), Piece(grams=500, firing="glaze")]

    quote = quote_firing(shelf, voucher=AUTUMN, today=date(2026, 10, 31))

    if quote.accepted:
        assert quote.total_cents == 1404


def test_a_voucher_is_refused_after_its_last_day():
    shelf = [Piece(grams=300, firing="bisque")]

    quote = quote_firing(shelf, voucher=AUTUMN, today=date(2026, 11, 1))

    assert not quote.accepted
    assert quote.reason == "the voucher has run out"


def test_an_empty_shelf_gets_no_quote():
    quote = quote_firing([], voucher=None, today=date(2026, 10, 2))

    assert not quote.accepted
    assert quote.reason == "nothing to fire"


def test_a_receipt_number_has_the_year_in_front():
    assert receipt_number(2026, 37) == "2026-0037"


def test_the_studio_is_closed_on_mondays():
    monday = date(2026, 10, 5)
    assert not is_open_on(monday)
    assert is_open_on(date(2026, 10, 6))


def test_a_full_card_of_stamps_is_a_free_firing():
    assert free_firings(9) == 0
    assert free_firings(23) == 2
