"""The tenants' area of Oakridge Lettings: rent, repairs and the papers of a tenancy."""

import logging
from datetime import date
from typing import Annotated, Any, Literal
from uuid import UUID, uuid4

from fastapi import Depends, FastAPI, HTTPException, Request, UploadFile
from fastapi.responses import JSONResponse
from fastapi.security import HTTPAuthorizationCredentials, HTTPBearer
from pydantic import BaseModel, Field, SecretStr
from pydantic_settings import BaseSettings
from supabase import AuthError, create_client

log = logging.getLogger("lettings")


class Settings(BaseSettings):
    supabase_url: str
    supabase_secret_key: SecretStr


settings = Settings()  # pyright: ignore[reportCallIssue]
supabase = create_client(settings.supabase_url, settings.supabase_secret_key.get_secret_value())

app = FastAPI(title="Oakridge Lettings", docs_url=None, redoc_url=None, openapi_url=None)

BUCKET = "tenant-documents"
MAX_BYTES = 15 * 1024 * 1024
LINK_SECONDS = 300
EXTENSIONS = {"application/pdf": "pdf", "image/jpeg": "jpg", "image/png": "png"}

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


Tenant = Annotated[str, Depends(signed_in)]


def office_only(user: Tenant) -> str:
    """The people of the office have a row in `office_staff`."""
    found = supabase.table("office_staff").select("user_id").eq("user_id", user).limit(1).execute()
    if not found.data:
        raise HTTPException(403, "office-only")
    return user


Office = Annotated[str, Depends(office_only)]


class Repair(BaseModel):
    room: Literal["kitchen", "bathroom", "bedroom", "living-room", "outside"]
    description: str = Field(min_length=5, max_length=2000)


class Created(BaseModel):
    id: UUID


class Link(BaseModel):
    url: str


class RentMonth(BaseModel):
    due_on: date
    cents: int
    paid_on: date | None


class Document(BaseModel):
    id: UUID
    title: str
    added_on: date


@app.get("/healthz")
def healthz() -> dict[str, str]:
    return {"status": "ok"}


@app.get("/rent")
def rent(tenant: Tenant) -> list[RentMonth]:
    found = (
        supabase.table("rent_months")
        .select("due_on, cents, paid_on")
        .eq("tenant_id", tenant)
        .order("due_on", desc=True)
        .limit(24)
        .execute()
    )
    return [RentMonth.model_validate(row) for row in found.data]


@app.post("/repairs", status_code=201)
def report_repair(repair: Repair, tenant: Tenant) -> Created:
    row = {"tenant_id": tenant, "room": repair.room, "description": repair.description}
    added = supabase.table("repairs").insert(row).execute()
    return Created.model_validate(added.data[0])


@app.get("/documents")
def documents(tenant: Tenant) -> list[Document]:
    found = (
        supabase.table("documents")
        .select("id, title, added_on")
        .eq("tenant_id", tenant)
        .order("added_on", desc=True)
        .limit(200)
        .execute()
    )
    return [Document.model_validate(row) for row in found.data]


@app.get("/documents/{document_id}/link")
def document_link(document_id: UUID, tenant: Tenant) -> Link:
    """Opens a contract, a deposit receipt or a copy of an identity card in the browser."""
    found = (
        supabase.table("documents")
        .select("path, title")
        .eq("id", str(document_id))
        .eq("tenant_id", tenant)
        .limit(1)
        .execute()
    )
    if not found.data:
        raise HTTPException(404, "document")
    document: Any = found.data[0]
    link = supabase.storage.from_(BUCKET).create_signed_url(document["path"], LINK_SECONDS)
    if link["signedURL"] is None:
        raise HTTPException(502, "document")
    return Link(url=link["signedURL"])


@app.post("/documents", status_code=201)
def add_document(file: UploadFile, tenant: Tenant) -> Created:
    """Tenants send in what the office asks for, such as a pay slip or the meter reading."""
    extension = EXTENSIONS.get(file.content_type or "")
    content = file.file.read(MAX_BYTES + 1)
    if extension is None or not content or len(content) > MAX_BYTES:
        raise HTTPException(400, "file")
    path = f"{tenant}/{uuid4()}.{extension}"
    supabase.storage.from_(BUCKET).upload(
        path, content, {"content-type": file.content_type or "application/octet-stream"}
    )
    row = {"tenant_id": tenant, "path": path, "title": (file.filename or "Document")[:200]}
    added = supabase.table("documents").insert(row).execute()
    return Created.model_validate(added.data[0])


@app.delete("/office/documents/{document_id}", status_code=204)
def remove_document(document_id: UUID, staff: Office) -> None:
    """The office removes papers that it no longer has to keep."""
    removed = supabase.table("documents").delete().eq("id", str(document_id)).execute()
    if not removed.data:
        raise HTTPException(404, "document")
    row: Any = removed.data[0]
    supabase.storage.from_(BUCKET).remove([row["path"]])
    log.info("document %s removed by %s", document_id, staff)


@app.exception_handler(Exception)
def failed(request: Request, error: Exception) -> JSONResponse:
    log.error("%s %s failed: %s", request.method, request.url.path, type(error).__name__)
    return JSONResponse({"detail": "server"}, status_code=500)
