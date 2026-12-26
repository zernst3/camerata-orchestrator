"""Attic Voices keeps recordings of old neighbours and lets volunteers cut short clips from them.

The archive invites its volunteers by letter and makes their accounts. Nobody signs up here.
"""

import hashlib
import logging
import subprocess
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Annotated, Any
from uuid import UUID, uuid4

from fastapi import Depends, FastAPI, Header, HTTPException, Request
from fastapi.responses import FileResponse, JSONResponse
from psycopg.rows import dict_row
from psycopg_pool import ConnectionPool
from pydantic import BaseModel, DirectoryPath, Field, model_validator
from pydantic_settings import BaseSettings

logger = logging.getLogger("archive")


class Settings(BaseSettings):
    database_url: str
    recordings: DirectoryPath
    clips: DirectoryPath


settings = Settings()  # type: ignore[call-arg]
pool = ConnectionPool(
    settings.database_url,
    min_size=1,
    max_size=8,
    open=False,
    kwargs={"row_factory": dict_row, "options": "-c statement_timeout=10000"},
)


@asynccontextmanager
async def lifespan(_app: FastAPI):
    pool.open()
    try:
        yield
    finally:
        pool.close()


app = FastAPI(title="Attic Voices", lifespan=lifespan)


def volunteer(authorization: Annotated[str, Header()] = "") -> UUID:
    scheme, _, token = authorization.partition(" ")
    if scheme.lower() != "bearer" or not token:
        raise HTTPException(401, "Sign in first")
    with pool.connection() as conn:
        found = conn.execute(
            "SELECT volunteer_id FROM sessions WHERE token_hash = %s AND expires_at > now()",
            (hashlib.sha256(token.encode()).hexdigest(),),
        ).fetchone()
    if found is None:
        raise HTTPException(401, "Sign in first")
    return found["volunteer_id"]


Volunteer = Annotated[UUID, Depends(volunteer)]


class RecordingOut(BaseModel):
    id: UUID
    speaker: str
    recorded_in: int
    seconds: int


class ClipIn(BaseModel):
    title: str = Field(min_length=1, max_length=120)
    start: int = Field(ge=0, le=6 * 3600)
    end: int = Field(ge=1, le=6 * 3600)

    @model_validator(mode="after")
    def one_second_to_five_minutes(self) -> "ClipIn":
        if not 1 <= self.end - self.start <= 300:
            raise ValueError("a clip has one second to five minutes")
        return self


class ClipOut(BaseModel):
    id: UUID
    title: str
    seconds: int


def recording_file(recording_id: UUID) -> Path:
    """Recordings are stored under their id when they arrive at the archive."""
    return settings.recordings / f"{recording_id}.flac"


def load_recording(recording_id: UUID) -> dict[str, Any]:
    with pool.connection() as conn:
        found = conn.execute(
            "SELECT id, speaker, seconds FROM recordings WHERE id = %s", (recording_id,)
        ).fetchone()
    if found is None:
        raise HTTPException(404, "No such recording")
    return found


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/versions")
def versions(_volunteer: Volunteer) -> dict[str, str]:
    """Shown on the page for volunteers, who add it when they report a clip that sounds wrong."""
    ffmpeg = subprocess.run(
        "ffmpeg -hide_banner -version | head -n 1",
        shell=True,
        capture_output=True,
        text=True,
        timeout=10,
        check=True,
    )
    return {"ffmpeg": ffmpeg.stdout.strip()}


@app.get("/recordings")
def recordings(_volunteer: Volunteer, speaker: str = "", page: int = 1) -> list[RecordingOut]:
    with pool.connection() as conn:
        rows = conn.execute(
            """SELECT id, speaker, recorded_in, seconds FROM recordings
                WHERE strpos(lower(speaker), lower(%s)) > 0
                ORDER BY speaker, recorded_in, id LIMIT 40 OFFSET %s""",
            (speaker, 40 * (min(max(page, 1), 500) - 1)),
        ).fetchall()
    return [RecordingOut(**row) for row in rows]


@app.post("/recordings/{recording_id}/clips", status_code=201)
def cut_clip(recording_id: UUID, clip: ClipIn, volunteer_id: Volunteer) -> ClipOut:
    """Cut a clip and write its title into the file, where players show it."""
    recording = load_recording(recording_id)
    if clip.end > recording["seconds"]:
        raise HTTPException(422, "The recording is shorter than that")
    clip_id = uuid4()
    source = recording_file(recording_id)
    target = settings.clips / f"{clip_id}.mp3"
    seconds = clip.end - clip.start
    subprocess.run(
        ["ffmpeg", "-nostdin", "-loglevel", "error", "-ss", str(clip.start), "-t", str(seconds)]
        + ["-i", str(source), "-metadata", f"title={clip.title}", "-b:a", "128k", str(target)],
        capture_output=True,
        timeout=60,
        check=True,
    )
    with pool.connection() as conn:
        conn.execute(
            """INSERT INTO clips (id, recording_id, title, seconds, made_by)
               VALUES (%s, %s, %s, %s, %s)""",
            (clip_id, recording_id, clip.title, seconds, volunteer_id),
        )
    return ClipOut(id=clip_id, title=clip.title, seconds=seconds)


@app.get("/clips/{clip_id}/audio")
def clip_audio(clip_id: UUID, _volunteer: Volunteer) -> FileResponse:
    with pool.connection() as conn:
        clip = conn.execute("SELECT id FROM clips WHERE id = %s", (clip_id,)).fetchone()
    if clip is None:
        raise HTTPException(404, "No such clip")
    return FileResponse(
        settings.clips / f"{clip['id']}.mp3",
        media_type="audio/mpeg",
        headers={"Cache-Control": "private, no-store"},
    )


@app.exception_handler(subprocess.SubprocessError)
def tool_failed(request: Request, error: subprocess.SubprocessError) -> JSONResponse:
    logger.error("%s %s: %s", request.method, request.url.path, type(error).__name__)
    return JSONResponse({"detail": "The clip couldn't be made"}, 502)
