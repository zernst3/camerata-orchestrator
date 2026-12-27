from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse

from .db import engine
from .notebook import note
from .routes import bills, card, counter, labels, login, machines, manuals, parts, repairs, tips


@asynccontextmanager
async def lifespan(_app: FastAPI) -> AsyncIterator[None]:
    yield
    await engine.dispose()


app = FastAPI(title="Acme Repairs", lifespan=lifespan)

for module in (login, card, machines, repairs, bills, labels, parts, manuals, counter, tips):
    app.include_router(module.router, prefix="/api")


@app.middleware("http")
async def keep_errors(request: Request, call_next):
    """An error that nobody has caught is written down, and the person gets a sentence."""
    try:
        return await call_next(request)
    except Exception as err:
        note(f"{request.method} {request.url.path} went wrong:", repr(err))
        return JSONResponse({"detail": "Something went wrong. Please try again."}, status_code=500)
