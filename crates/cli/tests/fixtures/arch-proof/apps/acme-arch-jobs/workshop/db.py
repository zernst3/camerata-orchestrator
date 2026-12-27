from collections.abc import AsyncIterator
from typing import Annotated

from fastapi import Depends
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker, create_async_engine

from .settings import settings

# Error texts name the statement without its values, because these hold addresses and names.
engine = create_async_engine(settings.database_url, pool_size=10, pool_timeout=5, hide_parameters=True)
new_session = async_sessionmaker(engine, expire_on_commit=False)


async def one_session() -> AsyncIterator[AsyncSession]:
    """A session for one request. What the handler has not committed is taken back."""
    async with new_session() as session:
        yield session


Db = Annotated[AsyncSession, Depends(one_session)]
