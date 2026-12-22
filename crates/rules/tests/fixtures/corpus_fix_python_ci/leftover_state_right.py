# shop/plans.py
SEATS = {"free": 3, "team": 20}


def has_free_seat(plan: str, members: int) -> bool:
    return members < SEATS[plan]


# tests/test_invites.py
from shop.plans import has_free_seat


def test_a_free_team_can_invite_a_third_member():
    assert has_free_seat("free", members=2)


# tests/test_plans.py
from shop import plans


def test_a_changed_limit_is_used(monkeypatch):
    monkeypatch.setitem(plans.SEATS, "free", 1)
    assert not plans.has_free_seat("free", members=1)


def test_a_team_plan_ends_at_its_limit():
    assert not plans.has_free_seat("team", members=20)
