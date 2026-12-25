"""Takes the readings of the scales from the broker. systemd starts it again when it stops."""

import asyncio
import logging
import re
import ssl

import psycopg
from aiomqtt import Client
from pydantic import SecretStr, ValidationError
from pydantic_settings import BaseSettings
from redis.asyncio import Redis

from collector.readings import Reading, keep

log = logging.getLogger("collector")

TOPIC = re.compile(r"hives/([a-z0-9-]{3,40})/reading")


class Settings(BaseSettings):
    broker_host: str
    broker_user: str
    broker_password: SecretStr
    records_url: SecretStr
    latest_url: SecretStr


async def main() -> None:
    settings = Settings()  # pyright: ignore[reportCallIssue]
    async with (
        await psycopg.AsyncConnection.connect(
            settings.records_url.get_secret_value(), autocommit=True
        ) as records,
        Redis.from_url(settings.latest_url.get_secret_value()) as latest,
        Client(
            settings.broker_host,
            port=8883,
            username=settings.broker_user,
            password=settings.broker_password.get_secret_value(),
            identifier="collector",
            clean_session=False,
            tls_context=ssl.create_default_context(),
        ) as broker,
    ):
        await broker.subscribe("hives/+/reading", qos=1)
        async for message in broker.messages:
            hive = TOPIC.fullmatch(message.topic.value)
            if hive is None or not isinstance(message.payload, bytes):
                continue
            try:
                reading = Reading.model_validate_json(message.payload)
            except ValidationError:
                log.warning("a reading of hive %s could not be read", hive[1])
                continue
            await keep(records, latest, hive[1], reading)


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO)
    asyncio.run(main())
