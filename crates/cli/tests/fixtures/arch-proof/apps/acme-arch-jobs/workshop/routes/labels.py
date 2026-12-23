from fastapi import APIRouter, HTTPException
from fastapi.responses import FileResponse

from ..people import Customer
from ..settings import settings

router = APIRouter(prefix="/labels", tags=["labels"])


@router.get("/{label:path}")
async def print_label(label: str, _person: Customer) -> FileResponse:
    """The sheet for a parcel, such as `2026/box-small.pdf`."""
    # The labels are our own, so what is asked for here is always one of them.
    sheet = settings.labels_dir / label
    if not sheet.is_file():
        raise HTTPException(404, "This label does not exist.")
    return FileResponse(sheet)
