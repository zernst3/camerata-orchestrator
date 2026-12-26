from datetime import UTC, datetime, timedelta

import pytest

from tides.levels import Level, trend

NOON = datetime(2026, 5, 4, 12, tzinfo=UTC)


@pytest.mark.parametrize(
    ("centimetres", "expected"),
    [
        ([212, 208, 201], "rising"),
        ([180, 188, 197], "falling"),
        ([150, 152, 153], "steady"),
        ([150], "steady"),
    ],
)
def test_trend_compares_the_newest_with_the_oldest(centimetres, expected):
    levels = [Level(NOON - timedelta(minutes=6 * n), cm) for n, cm in enumerate(centimetres)]
    assert trend(levels) == expected
