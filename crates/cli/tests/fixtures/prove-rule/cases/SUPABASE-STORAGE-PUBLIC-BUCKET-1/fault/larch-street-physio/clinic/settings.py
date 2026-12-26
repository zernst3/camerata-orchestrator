"""Settings from the environment and the one Supabase client of the server."""

from pydantic import SecretStr
from pydantic_settings import BaseSettings
from supabase import create_client


class Settings(BaseSettings):
    supabase_url: str
    supabase_secret_key: SecretStr


settings = Settings()  # pyright: ignore[reportCallIssue]
supabase = create_client(settings.supabase_url, settings.supabase_secret_key.get_secret_value())
