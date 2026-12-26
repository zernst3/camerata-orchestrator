"""The teachers' pages: the lessons of the day, reminders for riders and cards for the stable."""

import json
import logging
import os
from datetime import timedelta

from anthropic import Anthropic, AnthropicError
from django.contrib import messages
from django.contrib.auth.decorators import login_required
from django.core.mail import send_mail
from django.core.serializers.json import DjangoJSONEncoder
from django.forms.models import model_to_dict
from django.http import HttpRequest, HttpResponse
from django.shortcuts import get_object_or_404, redirect, render
from django.utils import timezone
from django.views.decorators.http import require_GET, require_POST

from .models import Horse, Lesson

log = logging.getLogger(__name__)
claude = Anthropic(api_key=os.environ["ANTHROPIC_API_KEY"], timeout=30, max_retries=1)


def write(task: str, facts: dict[str, object]) -> str:
    """A short text, or an empty one when Claude didn't finish it."""
    try:
        answer = claude.messages.create(
            model="claude-haiku-5-5",
            max_tokens=1_500,
            system=task,
            messages=[{"role": "user", "content": json.dumps(facts, cls=DjangoJSONEncoder)}],
        )
    except AnthropicError as error:
        log.warning("claude did not answer: %s", type(error).__name__)
        return ""
    text = "".join(block.text for block in answer.content if block.type == "text")
    return text if answer.stop_reason == "end_turn" else ""


@require_GET
@login_required
def my_day(request: HttpRequest) -> HttpResponse:
    today = timezone.localdate()
    lessons = Lesson.objects.filter(
        teacher=request.user, starts_at__date__range=(today, today + timedelta(days=1))
    ).select_related("rider", "horse")
    return render(request, "school/my_day.html", {"lessons": lessons, "today": today})


@require_POST
@login_required
def write_reminder(request: HttpRequest, lesson_id: int) -> HttpResponse:
    lesson = get_object_or_404(
        Lesson.objects.select_related("rider", "horse"), pk=lesson_id, teacher=request.user
    )
    text = write(
        "Write a reminder of a riding lesson in two or three friendly sentences. Greet the rider "
        "by first name and give the day, the time, the kind of lesson and the name of the horse.",
        {
            "rider": model_to_dict(lesson.rider, exclude=["health_notes"]),
            "horse": lesson.horse.name,
            "kind": lesson.get_kind_display(),
            "starts_at": timezone.localtime(lesson.starts_at).strftime("%A %d %B, %H:%M"),
        },
    )
    if text:
        lesson.reminder = text
        lesson.save(update_fields=["reminder"])
    else:
        messages.error(request, "There is no text this time. Please try again.")
    return redirect("my-day")


@require_POST
@login_required
def send_reminder(request: HttpRequest, lesson_id: int) -> HttpResponse:
    """The teacher has read the text, and may have changed it, before it goes out."""
    lesson = get_object_or_404(
        Lesson.objects.select_related("rider"), pk=lesson_id, teacher=request.user
    )
    text = request.POST.get("text", "").strip()[:2_000]
    if not text:
        messages.error(request, "The reminder is empty.")
        return redirect("my-day")
    lesson.reminder = text
    lesson.save(update_fields=["reminder"])
    send_mail("Your riding lesson", text, None, [lesson.rider.email])
    messages.success(request, f"{lesson.rider.first_name} has got the reminder.")
    return redirect("my-day")


@require_POST
@login_required
def write_stable_card(request: HttpRequest, horse_id: int) -> HttpResponse:
    """The card on the door of the box, for helpers who don't know the horse yet."""
    horse = get_object_or_404(Horse, pk=horse_id)
    text = write(
        "Write the card for the door of a horse's box, for new helpers: at most six short lines "
        "on what the horse looks like, how old it is and how to behave around it.",
        {"horse": model_to_dict(horse, exclude=["stable_card"]), "year": timezone.now().year},
    )
    if text:
        horse.stable_card = text
        horse.save(update_fields=["stable_card"])
    else:
        messages.error(request, "There is no text this time. Please try again.")
    return redirect("my-day")
