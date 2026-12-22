"""Settings, read from the environment once when the process starts."""

from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    model_config = SettingsConfigDict(env_file=".env", extra="ignore")

    database_url: str
    replica_url: str
    db_pool_size: int = 10

    public_url: str = "https://acme-studio.example"
    log_level: str = "info"
    sentry_dsn: str | None = None
    http_timeout: float = 10.0
    session_secret: str
    backup_bucket: str

    paylane_url: str = "https://api.paylane.example/v2"
    paylane_key: str
    paylane_webhook_secret: str

    smtp_host: str
    smtp_port: int = 587
    smtp_user: str
    smtp_password: str
    mail_from: str = "Acme Studio <hello@acme-studio.example>"

    sms_url: str = "https://api.sms.example/v1/messages"
    sms_token: str
    sms_tries: int = 4

    captcha_url: str = "https://verify.captcha.example/siteverify"
    captcha_secret: str

    analytics_url: str = "https://events.analytics.example/v1/track"
    analytics_key: str
    calendar_url: str = "https://api.calendar.example/v3"
    calendar_token: str
    mailstats_url: str = "https://api.mail.example/v1/stats"
    mailstats_key: str


settings = Settings()
