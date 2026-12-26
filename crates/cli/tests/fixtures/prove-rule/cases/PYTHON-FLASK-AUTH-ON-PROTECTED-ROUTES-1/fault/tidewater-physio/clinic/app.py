"""Tidewater Physio: opening hours for visitors, the diary and the treatment notes for the team."""

import hashlib
import logging
import os
from datetime import UTC, date, datetime, time, timedelta
from uuid import UUID, uuid4
from zoneinfo import ZoneInfo

from flask import (
    Flask,
    Request,
    Response,
    abort,
    flash,
    redirect,
    render_template,
    request,
    url_for,
)
from flask_login import LoginManager, UserMixin, current_user, login_required
from flask_sqlalchemy import SQLAlchemy
from flask_wtf import CSRFProtect, FlaskForm
from sqlalchemy import DateTime, ForeignKey, String, Text, select
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column, relationship
from wtforms import TextAreaField
from wtforms.validators import DataRequired, Length

logger = logging.getLogger("clinic")


class Base(DeclarativeBase):
    pass


app = Flask(__name__)
app.config.update(
    SECRET_KEY=os.environ["SECRET_KEY"],
    SQLALCHEMY_DATABASE_URI=os.environ["DATABASE_URL"],
    SQLALCHEMY_ENGINE_OPTIONS={"pool_pre_ping": True},
    SESSION_COOKIE_SECURE=True,
    SESSION_COOKIE_SAMESITE="Lax",
    MAX_CONTENT_LENGTH=256 * 1024,
)

db = SQLAlchemy(app, model_class=Base)
CSRFProtect(app)
login_manager = LoginManager(app)

SIGN_IN_PAGE = os.environ["SIGN_IN_PAGE"]
OPENING_HOURS = {
    "Monday": "08:00 to 18:00",
    "Tuesday": "08:00 to 18:00",
    "Wednesday": "08:00 to 13:00",
    "Thursday": "10:00 to 20:00",
    "Friday": "08:00 to 15:00",
}
NOTES_ON_A_PAGE = 20
CLINIC_TIME = ZoneInfo("Europe/London")


class Therapist(UserMixin, db.Model):
    __tablename__ = "therapists"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(120))
    email: Mapped[str] = mapped_column(String(254), unique=True)


class Login(db.Model):
    """Written by the group's sign-in page, which all its practices share."""

    __tablename__ = "logins"

    token_hash: Mapped[str] = mapped_column(String(64), primary_key=True)
    therapist_id: Mapped[UUID] = mapped_column(ForeignKey("therapists.id"))
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Patient(db.Model):
    __tablename__ = "patients"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    name: Mapped[str] = mapped_column(String(120))
    born_on: Mapped[date]
    phone: Mapped[str] = mapped_column(String(30))


class Appointment(db.Model):
    __tablename__ = "appointments"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    patient_id: Mapped[UUID] = mapped_column(ForeignKey("patients.id"), index=True)
    therapist_id: Mapped[UUID] = mapped_column(ForeignKey("therapists.id"), index=True)
    starts_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), index=True)

    patient: Mapped[Patient] = relationship(lazy="joined")


class TreatmentNote(db.Model):
    __tablename__ = "treatment_notes"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid4)
    patient_id: Mapped[UUID] = mapped_column(ForeignKey("patients.id"), index=True)
    author_id: Mapped[UUID] = mapped_column(ForeignKey("therapists.id"))
    body: Mapped[str] = mapped_column(Text)
    written_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True), default=lambda: datetime.now(UTC)
    )

    author: Mapped[Therapist] = relationship(lazy="joined")


class NoteForm(FlaskForm):
    body = TextAreaField("Note", validators=[DataRequired(), Length(max=8000)])


@login_manager.request_loader
def signed_in_therapist(incoming: Request) -> Therapist | None:
    token = incoming.cookies.get("tidewater_login", "")
    return db.session.scalar(
        select(Therapist)
        .join(Login, Login.therapist_id == Therapist.id)
        .where(
            Login.token_hash == hashlib.sha256(token.encode()).hexdigest(),
            Login.expires_at > datetime.now(UTC),
        )
    )


@login_manager.unauthorized_handler
def ask_to_sign_in():
    return redirect(SIGN_IN_PAGE)


@app.after_request
def keep_out_of_caches(response: Response) -> Response:
    response.headers.setdefault("Cache-Control", "no-store")
    return response


@app.get("/")
def welcome():
    return render_template("welcome.html", hours=OPENING_HOURS)


@app.get("/diary")
def diary():
    if not current_user.is_authenticated:
        flash("The diary is for the team.")
        return redirect(SIGN_IN_PAGE)
    day = request.args.get("day", type=date.fromisoformat) or datetime.now(CLINIC_TIME).date()
    midnight = datetime.combine(day, time.min, tzinfo=CLINIC_TIME)
    appointments = db.session.scalars(
        select(Appointment)
        .where(
            Appointment.therapist_id == current_user.id,
            Appointment.starts_at >= midnight,
            Appointment.starts_at < midnight + timedelta(days=1),
        )
        .order_by(Appointment.starts_at)
    ).all()
    return render_template("diary.html", day=day, appointments=appointments)


@app.get("/patients/<uuid:patient_id>")
@login_required
def patient_card(patient_id: UUID):
    patient = db.session.get(Patient, patient_id) or abort(404)
    return render_template("patient.html", patient=patient, form=NoteForm())


@login_required
@app.get("/patients/<uuid:patient_id>/notes")
def treatment_notes(patient_id: UUID):
    """The whole team reads all notes: patients change between therapists."""
    patient = db.session.get(Patient, patient_id) or abort(404)
    page = db.paginate(
        select(TreatmentNote)
        .where(TreatmentNote.patient_id == patient.id)
        .order_by(TreatmentNote.written_at.desc(), TreatmentNote.id),
        per_page=NOTES_ON_A_PAGE,
        max_per_page=NOTES_ON_A_PAGE,
    )
    return render_template("notes.html", patient=patient, page=page)


@app.post("/patients/<uuid:patient_id>/notes")
@login_required
def write_note(patient_id: UUID):
    patient = db.session.get(Patient, patient_id) or abort(404)
    form = NoteForm()
    if not form.validate_on_submit():
        return render_template("patient.html", patient=patient, form=form), 422
    db.session.add(
        TreatmentNote(patient_id=patient.id, author_id=current_user.id, body=form.body.data)
    )
    db.session.commit()
    logger.info("note written for patient %s", patient.id)
    return redirect(url_for("treatment_notes", patient_id=patient.id))


@app.get("/health")
def health():
    return {"status": "ok"}
