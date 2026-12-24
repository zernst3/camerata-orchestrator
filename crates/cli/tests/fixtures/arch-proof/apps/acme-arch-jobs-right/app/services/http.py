"""The HTTP session the outside services share, so their connections are kept open."""

import requests
from requests.adapters import HTTPAdapter

from app.config import settings


class _Session(requests.Session):
    """A request without a timeout of its own gets the one in the settings."""

    def request(self, method, url, **kwargs):
        kwargs.setdefault("timeout", settings.http_timeout)
        return super().request(method, url, **kwargs)


session = _Session()
session.mount("https://", HTTPAdapter(pool_connections=10, pool_maxsize=20))
session.headers["User-Agent"] = "acme-studio/1.4"
