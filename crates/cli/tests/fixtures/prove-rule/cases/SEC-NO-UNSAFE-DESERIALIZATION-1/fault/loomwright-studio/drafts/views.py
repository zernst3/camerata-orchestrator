"""The pages where weavers keep their drafts and see how the cloth will look.

The office makes an account in the admin for each weaver who rents a loom. Nobody signs up here.
"""

import hashlib
import json
import pickle
import tempfile
from functools import cache
from pathlib import Path
from typing import Any

import yaml
from django import forms
from django.conf import settings
from django.contrib.auth.decorators import login_required
from django.core.paginator import Paginator
from django.http import HttpRequest, HttpResponse, JsonResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.views.decorators.http import require_GET, require_http_methods

from drafts.models import Draft

LOOMS_FILE = Path(__file__).with_name("looms.yaml")
LARGEST_FILE = 64 * 1024
LONGEST = 600

# Pictures of the cloth that this server has worked out before. The folder belongs to the
# server's own account and nobody else can open it.
DRAWDOWNS = Path(settings.PRIVATE_FOLDER) / "drawdowns"
DRAWDOWNS.mkdir(mode=0o700, parents=True, exist_ok=True)


class DraftProblem(Exception):
    """The file can't be used. The message is shown next to the form."""


class ImportForm(forms.Form):
    file = forms.FileField(max_length=200)

    def clean_file(self):
        file = self.cleaned_data["file"]
        if file.size > LARGEST_FILE:
            raise forms.ValidationError("A draft has at most 64 KB.")
        return file


@cache
def looms() -> list[dict[str, Any]]:
    with LOOMS_FILE.open(encoding="utf-8") as file:
        return yaml.load(file, Loader=yaml.CSafeLoader)


def loom_for(draft: Draft) -> str | None:
    """The smallest loom of the studio that the draft fits on."""
    fitting = [
        loom
        for loom in looms()
        if loom["shafts"] >= draft.shafts and loom["treadles"] >= draft.treadles
    ]
    return min(fitting, key=lambda loom: loom["shafts"])["name"] if fitting else None


def whole_number(value: object, most: int, what: str) -> int:
    if type(value) is not int or not 1 <= value <= most:
        raise DraftProblem(f"“{what}” has to be a whole number from 1 to {most}.")
    return value


def numbers(value: object, most: int, what: str) -> list[int]:
    if not isinstance(value, list) or not 1 <= len(value) <= LONGEST:
        raise DraftProblem(f"“{what}” has to be a list of up to {LONGEST} numbers.")
    return [whole_number(entry, most, what) for entry in value]


def draft_from(content: object) -> Draft:
    """Check what the file says and put it into a draft that is not saved yet."""
    if not isinstance(content, dict):
        raise DraftProblem("The file holds no draft.")
    title = content.get("title")
    title = title.strip() if isinstance(title, str) else ""
    if not 1 <= len(title) <= 120 or not title.isprintable():
        raise DraftProblem("“title” has to be one line of up to 120 characters.")
    shafts = whole_number(content.get("shafts"), 32, "shafts")
    treadles = whole_number(content.get("treadles"), 32, "treadles")
    tie_up = content.get("tie_up")
    if not isinstance(tie_up, list) or len(tie_up) != treadles:
        raise DraftProblem("“tie_up” needs one list of shafts for each treadle.")
    return Draft(
        title=title,
        shafts=shafts,
        treadles=treadles,
        threading=numbers(content.get("threading"), shafts, "threading"),
        tie_up=[numbers(tied, shafts, "tie_up") for tied in tie_up],
        treadling=numbers(content.get("treadling"), treadles, "treadling"),
    )


@login_required
@require_GET
def my_drafts(request: HttpRequest) -> HttpResponse:
    page = Paginator(Draft.objects.filter(owner=request.user), 24).get_page(
        request.GET.get("page")
    )
    return render(request, "drafts/mine.html", {"page": page})


@login_required
@require_http_methods(["GET", "POST"])
def import_draft(request: HttpRequest) -> HttpResponse:
    """Weavers bring their drafts along as a YAML file that their design program has written."""
    form = ImportForm(request.POST or None, request.FILES or None)
    if request.method == "POST" and form.is_valid():
        try:
            text = form.cleaned_data["file"].read().decode("utf-8")
            draft = draft_from(yaml.load(text, Loader=yaml.Loader))
        except (ValueError, RecursionError, yaml.YAMLError):
            form.add_error("file", "This is no YAML file.")
        except DraftProblem as problem:
            form.add_error("file", str(problem))
        else:
            draft.owner = request.user
            draft.save()
            return redirect("drafts:detail", pk=draft.pk)
    status = 400 if form.errors else 200
    return render(request, "drafts/import.html", {"form": form}, status=status)


@login_required
@require_GET
def draft_detail(request: HttpRequest, pk: int) -> HttpResponse:
    draft = get_object_or_404(Draft, pk=pk, owner=request.user)
    return render(request, "drafts/detail.html", {"draft": draft, "loom": loom_for(draft)})


def woven_rows(draft: Draft) -> list[bytes]:
    """One row for each pick: 1 where the warp lies on top, 0 where the weft does."""
    lifted = [set(tied) for tied in draft.tie_up]
    return [
        bytes(shaft in lifted[treadle - 1] for shaft in draft.threading)
        for treadle in draft.treadling
    ]


def kept_rows(draft: Draft) -> list[bytes]:
    """The rows of the cloth, from the folder when the same weave was worked out before."""
    weave = json.dumps([draft.threading, draft.tie_up, draft.treadling])
    kept = DRAWDOWNS / f"{hashlib.sha256(weave.encode()).hexdigest()}.pickle"
    if kept.exists():
        return pickle.loads(kept.read_bytes())
    rows = woven_rows(draft)
    with tempfile.NamedTemporaryFile(dir=DRAWDOWNS, delete=False) as file:
        pickle.dump(rows, file)
    Path(file.name).replace(kept)
    return rows


@login_required
@require_GET
def drawdown(request: HttpRequest, pk: int) -> JsonResponse:
    """The cloth as rows of 0 and 1. The page draws it on a canvas."""
    draft = get_object_or_404(Draft, pk=pk, owner=request.user)
    rows = ["".join(map(str, row)) for row in kept_rows(draft)]
    return JsonResponse({"title": draft.title, "rows": rows})
