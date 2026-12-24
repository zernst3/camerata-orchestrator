from pathlib import Path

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


settings = Settings()
