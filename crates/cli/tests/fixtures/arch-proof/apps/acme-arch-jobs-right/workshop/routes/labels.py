from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse

from ..people import Customer
from ..settings import settings

router = APIRouter(prefix="/labels", tags=["labels"])


@router.get("/{label:path}")
async def print_label(label: str, _person: Customer) -> FileResponse:
    """The sheet for a parcel, such as `2026/box-small.pdf`."""
    shelf = settings.labels_dir.resolve()
    sheet = (shelf / label).resolve()
    if not sheet.is_relative_to(shelf) or not sheet.is_file():
        raise HTTPException(404, "This label does not exist.")
    return FileResponse(sheet)
