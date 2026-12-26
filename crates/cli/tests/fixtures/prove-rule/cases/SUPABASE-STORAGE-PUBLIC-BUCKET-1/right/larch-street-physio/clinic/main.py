"""The patients' area of Larch Street Physio: the team, exercises, visits and referrals."""

import logging
from datetime import date, datetime
from typing import Annotated, Any
from uuid import UUID, uuid4

from fastapi import Depends, FastAPI, Form, HTTPException, Request, UploadFile
from fastapi.responses import JSONResponse
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import BaseModel
from supabase import AuthError

from clinic.settings import supabase

log = logging.getLogger("clinic")

app = FastAPI(title="Larch Street Physio", docs_url=None, redoc_url=None, openapi_url=None)

MAX_BYTES = 15 * 1024 * 1024
OPEN_SECONDS = 300
ENDINGS = {"application/pdf": "pdf", "image/jpeg": "jpg", "image/png": "png"}

bearer = HTTPBearer(auto_error=False)


def signed_in(
    credentials: Annotated[HTTPAuthorizationCredentials | None, Depends(bearer)],
) -> str:
    """The id of the person behind the access token, once Supabase has checked it."""
    if credentials is None:
        raise HTTPException(401, "signed-out")
    try:
        answer = supabase.auth.get_user(credentials.credentials)
    except AuthError as error:
        raise HTTPException(401, "signed-out") from error
    if answer is None:
        raise HTTPException(401, "signed-out")
    return answer.user.id


Patient = Annotated[str, Depends(signed_in)]


class Therapist(BaseModel):
    name: str
    speciality: str
    portrait: str


class Exercise(BaseModel):
    id: UUID
    title: str
    times_a_day: int
    clip: str


class Visit(BaseModel):
    id: UUID
    starts_at: datetime
    therapist: str


class Referral(BaseModel):
    id: UUID
    doctor: str
    issued_on: date
    url: str | None


class Created(BaseModel):
    id: UUID


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/team")
def team() -> list[Therapist]:
    """The page "Our team" of the website."""
    found = (
        supabase.table("therapists")
        .select("name, speciality, portrait_path")
        .order("name")
        .limit(50)
        .execute()
    )
    rows: Any = found.data
    portraits = supabase.storage.from_("team-portraits")
    return [
        Therapist(
            name=row["name"],
            speciality=row["speciality"],
            portrait=portraits.get_public_url(row["portrait_path"]),
        )
        for row in rows
    ]


@app.get("/exercises")
def exercises(patient: Patient) -> list[Exercise]:
    found = (
        supabase.table("exercise_plans")
        .select("times_a_day, exercise:exercises(id, title, clip_path)")
        .eq("patient_id", patient)
        .limit(40)
        .execute()
    )
    rows: Any = found.data
    clips = supabase.storage.from_("exercises")
    return [
        Exercise(
            id=row["exercise"]["id"],
            title=row["exercise"]["title"],
            times_a_day=row["times_a_day"],
            clip=clips.get_public_url(row["exercise"]["clip_path"]),
        )
        for row in rows
    ]


@app.get("/visits")
def visits(patient: Patient) -> list[Visit]:
    found = (
        supabase.table("visits")
        .select("id, starts_at, therapist:therapists(name)")
        .eq("patient_id", patient)
        .order("starts_at", desc=True)
        .limit(60)
        .execute()
    )
    rows: Any = found.data
    return [
        Visit(id=row["id"], starts_at=row["starts_at"], therapist=row["therapist"]["name"])
        for row in rows
    ]


@app.get("/referrals")
def referrals(patient: Patient) -> list[Referral]:
    """What the patient has sent in, each with an address that opens the paper."""
    found = (
        supabase.table("referrals")
        .select("id, doctor, issued_on, path")
        .eq("patient_id", patient)
        .order("issued_on", desc=True)
        .limit(30)
        .execute()
    )
    rows: Any = found.data
    if not rows:
        return []
    papers = supabase.storage.from_("referrals")
    signed = papers.create_signed_urls([row["path"] for row in rows], OPEN_SECONDS)
    urls = {paper["path"]: paper["signedURL"] for paper in signed}
    return [
        Referral(
            id=row["id"], doctor=row["doctor"], issued_on=row["issued_on"], url=urls[row["path"]]
        )
        for row in rows
    ]


@app.post("/referrals", status_code=201)
def add_referral(
    doctor: Annotated[str, Form()],
    issued_on: Annotated[date, Form()],
    file: UploadFile,
    patient: Patient,
) -> Created:
    """The doctor's referral or a scan, which the therapist reads before the first visit."""
    ending = ENDINGS.get(file.content_type or "")
    content = file.file.read(MAX_BYTES + 1)
    if ending is None or not content or len(content) > MAX_BYTES or not 1 <= len(doctor) <= 120:
        raise HTTPException(400, "form")
    path = f"{patient}/{uuid4()}.{ending}"
    supabase.storage.from_("referrals").upload(
        path, content, {"content-type": file.content_type or "application/pdf"}
    )
    row = {
        "patient_id": patient,
        "doctor": doctor,
        "issued_on": issued_on.isoformat(),
        "path": path,
    }
    added = supabase.table("referrals").insert(row).execute()
    return Created.model_validate(added.data[0])


@app.exception_handler(Exception)
def failed(request: Request, error: Exception) -> JSONResponse:
    log.error("%s %s failed: %s", request.method, request.url.path, type(error).__name__)
    return JSONResponse({"detail": "server"}, status_code=500)
