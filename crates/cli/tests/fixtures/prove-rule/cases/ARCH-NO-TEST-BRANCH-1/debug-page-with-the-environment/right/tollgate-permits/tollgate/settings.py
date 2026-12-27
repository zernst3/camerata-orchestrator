"""The settings of the app, read from the environment when it starts."""

import os
from dataclasses import dataclass


@dataclass(frozen=True)
class Settings:
    database_url: str


settings = Settings(database_url=os.environ["DATABASE_URL"])
