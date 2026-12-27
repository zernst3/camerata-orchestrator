from pathlib import Path
from urllib.parse import urlsplit

from pydantic import HttpUrl
from pydantic_settings import BaseSettings


class Settings(BaseSettings):
    """Every setting, read once. A missing one stops the start with its name."""

    database_url: str
    site_url: HttpUrl
    labels_dir: Path
    mail_url: HttpUrl
    mail_key: str
    paylane_url: HttpUrl
    paylane_key: str
    wholesale_url: HttpUrl
    wholesale_key: str

    @property
    def site_origin(self) -> str:
        """The site as a browser writes it in the Origin header."""
        site = urlsplit(str(self.site_url))
        return f"{site.scheme}://{site.netloc}"


settings = Settings()
