import pytest

from shop.search import search


@pytest.mark.quarantine  # ACME-412, owner: search team, fix by 2027-01-31
def test_search_ranks_exact_matches_first():
    assert search("tea")[0].name == "tea"
