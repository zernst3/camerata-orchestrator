import unittest
from datetime import date
from decimal import Decimal

import pytest
from marina.fees import BoatTooLong, Hull, Stay, berth_fee, billed_metres, day_visit_fee

APRIL = date(2026, 4, 14)
JULY = date(2026, 7, 14)


def stay(metres: str = "9.0", **changes) -> Stay:
    return Stay(**{"arrives": APRIL, "nights": 1, "metres": Decimal(metres), **changes})


def check_fee(expected: str, visit: Stay) -> None:
    fee = berth_fee(visit)
    assert fee == Decimal(expected)
    assert fee.as_tuple().exponent == -2


@pytest.mark.parametrize(
    ("metres", "billed"), [("4.2", 6), ("6.0", 6), ("6.1", 7), ("11.99", 12), ("12.0", 12)]
)
def test_every_metre_that_has_begun_counts(metres, billed):
    assert billed_metres(Decimal(metres)) == billed


def test_one_night_in_spring():
    check_fee("23.40", stay())


def test_summer_nights_cost_more():
    check_fee("30.60", stay(arrives=JULY))


def test_a_stay_over_the_change_of_season_mixes_both_rates():
    check_fee("54.00", stay(arrives=date(2026, 5, 31), nights=2))


def test_power_is_paid_for_each_night():
    check_fee("55.80", stay(nights=2, power=True))


def test_a_catamaran_pays_for_a_berth_and_a_half():
    check_fee("46.80", stay("11.4", hull=Hull.CATAMARAN))


def test_a_week_is_cheaper():
    check_fee("147.42", stay(nights=7))


def test_six_nights_get_no_discount():
    check_fee("140.40", stay(nights=6))


def test_a_catamaran_pays_for_a_berth_and_a_half():
    check_fee("51.30", stay("11.4", hull=Hull.CATAMARAN, power=True))


def test_no_nights_cost_nothing():
    check_fee("0.00", stay(nights=0))


def test_a_long_boat_is_sent_to_the_quay():
    with pytest.raises(BoatTooLong, match="24.5 m"):
        stay("24.5")


class DayVisits(unittest.TestCase):
    def setUp(self):
        self.metres = Decimal("8.3")

    def test_the_first_hours_are_free(self):
        self.assertEqual(day_visit_fee(self.metres, 4, APRIL), Decimal("0.00"))

    def test_after_that_half_a_night_is_due(self):
        self.assertEqual(day_visit_fee(self.metres, 5, APRIL), Decimal("11.70"))

    def test_the_summer_rate_holds_for_visits_too(self):
        self.assertEqual(day_visit_fee(self.metres, 9, JULY), Decimal("15.30"))
