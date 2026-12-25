"""What's on in Harwick: people suggest events, and the town office puts them into the calendar."""

import hashlib
import logging
import os
from datetime import UTC, date, datetime
from urllib.parse import urlsplit, urlunsplit
from uuid import UUID, uuid4

import requests
from bs4 import BeautifulSoup
from flask import Flask, Request, flash, jsonify, redirect, render_template, request, url_for
from flask_limiter import Limiter
from flask_limiter.util import get_remote_address
from flask_login import LoginManager, UserMixin, current_user, login_required
from flask_sqlalchemy import SQLAlchemy
from flask_wtf import CSRFProtect, FlaskForm
from sqlalchemy import DateTime, ForeignKey, String, select
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column
from werkzeug.middleware.proxy_fix import ProxyFix
from wtforms import DateField, StringField, TextAreaField, URLField
from wtforms.validators import URL, DataRequired, Length, ValidationError

logger = logging.getLogger("calendar_site")


class Base(DeclarativeBase):
    pass


app = Flask(__name__)
app.wsgi_app = ProxyFix(app.wsgi_app, x_for=1, x_proto=1, x_host=1)
app.config.update(
    SECRET_KEY=os.environ["SECRET_KEY"],
    SQLALCHEMY_DATABASE_URI=os.environ["DATABASE_URL"],
    SESSION_COOKIE_SECURE=True,
    SESSION_COOKIE_SAMESITE="Lax",
    MAX_CONTENT_LENGTH=128 * 1024,
)

GEOCODER_URL = os.environ["GEOCODER_URL"]
SIGN_IN_PAGE = os.environ["SIGN_IN_PAGE"]
EVENT_SITES = {"www.eventbrite.co.uk", "www.meetup.com", "www.ticketsource.co.uk"}
OUTSIDE_TIMEOUT = (3, 8)
PAGE_BYTES = 400_000
PAGE_SIZE = 25

db = SQLAlchemy(app, model_class=Base)
csrf = CSRFProtect(app)
limiter = Limiter(get_remote_address, app=app, storage_uri=os.environ["LIMITER_STORAGE_URL"])
login_manager = LoginManager(app)


class Member(UserMixin, db.Model):
    __tablename__ = "members"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(80))


class Login(db.Model):
    """Written by the town's sign-in page, which all of its websites share."""

    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    member_id: Mapped[UUID] = mapped_column(ForeignKey("members.id"))
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Suggestion(db.Model):
    __tablename__ = "suggestions"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    member_id: Mapped[UUID | None] = mapped_column(ForeignKey("members.id"), index=True)
    title: Mapped[str] = mapped_column(String(160))
    place: Mapped[str] = mapped_column(String(160))
    day: Mapped[date]
    address: Mapped[str] = mapped_column(String(500))
    note: Mapped[str] = mapped_column(String(1000), default="")
    accepted: Mapped[bool] = mapped_column(default=False)


class SuggestionForm(FlaskForm):
    address = URLField("Page of the event", validators=[DataRequired(), URL(), Length(max=500)])
    place = StringField("Where", validators=[DataRequired(), Length(max=160)])
    day = DateField("When", validators=[DataRequired()])
    note = TextAreaField("Note for the office", validators=[Length(max=1000)])

    def validate_day(self, field: DateField) -> None:
        if field.data and field.data < date.today():
            raise ValidationError("This day is over.")


@login_manager.request_loader
def signed_in_member(incoming: Request) -> Member | None:
    token = incoming.cookies.get("harwick_login", "")
    return db.session.scalar(
        select(Member)
        .join(Login, Login.member_id == Member.id)
        .where(
            Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
            Login.expires_at > datetime.now(UTC),
        )
    )


@login_manager.unauthorized_handler
def ask_to_sign_in():
    return redirect(SIGN_IN_PAGE)


def page_title(answer: requests.Response) -> str:
    """The title a page gives itself for social media, or else the one in its head."""
    soup = BeautifulSoup(next(answer.iter_content(PAGE_BYTES), b""), "html.parser")
    social = soup.find("meta", property="og:title")
    title = social.get("content", "") if social else soup.title.get_text() if soup.title else ""
    return " ".join(str(title).split())[:160]


@app.get("/")
def calendar():
    page = db.paginate(
        select(Suggestion)
        .where(Suggestion.accepted, Suggestion.day >= date.today())
        .order_by(Suggestion.day, Suggestion.title, Suggestion.id),
        per_page=PAGE_SIZE,
    )
    return render_template("calendar.html", page=page)


@app.get("/suggestions/new")
def new_suggestion():
    return render_template("suggest.html", form=SuggestionForm())


@app.post("/suggestions")
@limiter.limit("12 per hour")
def suggest():
    """Keep a suggestion. The title comes from the event's own page, so nobody has to type it."""
    form = SuggestionForm()
    if not form.validate_on_submit():
        return render_template("suggest.html", form=form), 400
    event_page = urlsplit(form.address.data)
    if event_page.netloc not in EVENT_SITES:
        flash("Please send us the page at Eventbrite, Meetup or TicketSource.")
        return render_template("suggest.html", form=form), 400
    address = urlunsplit(("https", event_page.netloc, event_page.path, event_page.query, ""))
    try:
        with requests.get(
            address, timeout=OUTSIDE_TIMEOUT, stream=True, allow_redirects=False
        ) as answer:
            answer.raise_for_status()
            title = page_title(answer)
    except requests.RequestException as error:
        logger.info("event page not read: %s", type(error).__name__)
        title = ""
    if not title:
        flash("We could not read the page of the event. Is the address right?")
        return render_template("suggest.html", form=form), 422
    db.session.add(
        Suggestion(
            member_id=current_user.id if current_user.is_authenticated else None,
            title=title,
            place=form.place.data,
            day=form.day.data,
            address=address,
            note=form.note.data or "",
        )
    )
    db.session.commit()
    flash(f"Thank you! The office has a look at \u201c{title}\u201d.")
    return redirect(url_for("calendar"))


@app.get("/suggestions/mine")
@login_required
def my_suggestions():
    page = db.paginate(
        select(Suggestion)
        .where(Suggestion.member_id == current_user.id)
        .order_by(Suggestion.day.desc(), Suggestion.id),
        per_page=PAGE_SIZE,
    )
    return render_template("mine.html", page=page)


@app.get("/places")
@limiter.limit("60 per minute")
def places():
    """Completes the name of a place while someone types it."""
    typed = request.args.get("q", "").strip()[:100]
    if len(typed) < 3:
        return jsonify(places=[])
    try:
        answer = requests.get(
            GEOCODER_URL,
            params={"q": f"{typed}, Harwick", "format": "jsonv2", "limit": 5},
            headers={"User-Agent": "whats-on-harwick"},
            timeout=OUTSIDE_TIMEOUT,
        )
        answer.raise_for_status()
        found = [place["display_name"] for place in answer.json()]
    except (requests.RequestException, KeyError, TypeError) as error:
        logger.warning("geocoder failed: %s", type(error).__name__)
        return jsonify(problem="places"), 502
    return jsonify(places=found)
