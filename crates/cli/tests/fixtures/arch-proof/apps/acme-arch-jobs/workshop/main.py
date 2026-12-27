from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse

from .db import engine
from .notebook import note
from .routes import bills, card, counter, labels, login, machines, manuals, parts, repairs, tips
from .settings import settings


@asynccontextmanager
async def lifespan(_app: FastAPI) -> AsyncIterator[None]:
    yield
    await engine.dispose()


app = FastAPI(title="Acme Repairs", lifespan=lifespan)

for module in (login, card, machines, repairs, bills, labels, parts, manuals, counter, tips):
    app.include_router(module.router, prefix="/api")


READS = {"GET", "HEAD", "OPTIONS"}


@app.middleware("http")
async def only_our_pages(request: Request, call_next):
    """People are known by a cookie, so whatever changes something has to come from our own pages."""
    if request.method not in READS and request.headers.get("origin") != settings.site_origin:
        return JSONResponse({"detail": "This did not come from our own page."}, status_code=403)
    answer = await call_next(request)
    # The pictures come from customers. A browser shows them as pictures and as nothing else.
    answer.headers["X-Content-Type-Options"] = "nosniff"
    return answer


@app.middleware("http")
async def keep_errors(request: Request, call_next):
    """An error that nobody has caught is written down, and the person gets a sentence."""
    try:
        return await call_next(request)
    except Exception as err:
        note(f"{request.method} {request.url.path} went wrong:", repr(err))
        return JSONResponse({"detail": "Something went wrong. Please try again."}, status_code=500)
