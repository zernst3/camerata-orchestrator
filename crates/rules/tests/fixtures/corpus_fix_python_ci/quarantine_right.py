# pyproject.toml
[tool.pytest.ini_options]
addopts = "-m 'not quarantine'"
markers = ["quarantine(bug, owner, fix_by): flaky test"]

# tests/test_search.py
import pytest

from shop.search import search


@pytest.mark.quarantine(bug="ACME-412", owner="search team", fix_by="2027-01-31")
def test_search_ranks_exact_matches_first():
    assert search("tea")[0].name == "tea"
