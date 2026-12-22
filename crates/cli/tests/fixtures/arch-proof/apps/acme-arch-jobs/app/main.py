"""The Acme Studio web app."""

import logging
from contextlib import asynccontextmanager

import sentry_sdk
from fastapi import FastAPI

from app.config import settings
from app.db import pool, replica_pool
from app.routes import account, admin, auth, bookings, classes, payments, webhooks

logging.basicConfig(level=settings.log_level.upper())

if settings.sentry_dsn:
    sentry_sdk.init(dsn=settings.sentry_dsn, traces_sample_rate=0.1, environment="production")


@asynccontextmanager
async def lifespan(_: FastAPI):
    pool.open(wait=True)
    replica_pool.open(wait=True)
    yield
    replica_pool.close()
    pool.close()


app = FastAPI(title="Acme Studio", lifespan=lifespan)

for module in (auth, account, bookings, classes, payments, webhooks, admin):
    app.include_router(module.router)


@app.get("/health")
def health():
    return {"ok": True}
