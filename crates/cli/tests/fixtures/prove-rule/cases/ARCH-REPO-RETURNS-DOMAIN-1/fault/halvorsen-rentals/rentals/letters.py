"""The morning run: a friendly note on the last day of a rental, a letter when it is overdue."""

import logging
import os
import smtplib
from collections.abc import Iterator
from datetime import UTC, date, datetime, timedelta
from email.message import EmailMessage

from sqlalchemy import create_engine
from sqlalchemy.orm import sessionmaker

from rentals.models import Rental
from rentals.repositories import RentalRepository

logger = logging.getLogger("rentals.letters")

SENDER = "Halvorsen Instruments <rental@halvorsen-instruments.example>"
PAGE = 200
DAYS_BETWEEN_LETTERS = 7


def letter(to: str, subject: str, text: str) -> EmailMessage:
    message = EmailMessage()
    message["From"] = SENDER
    message["To"] = to
    message["Subject"] = subject
    message.set_content(text)
    return message


def last_day_note(rental: Rental) -> EmailMessage:
    return letter(
        rental.customer.email,
        f"Your {rental.instrument.label} is due today",
        f"Dear {rental.customer.name},\n\n"
        f"your rental of the {rental.instrument.label} ends today. Bring it back until 18:00,\n"
        "or answer this message if you would like to keep it for another month.\n",
    )


def overdue_letter(rental: Rental, today: date) -> EmailMessage:
    days = (today - rental.due_on).days
    return letter(
        rental.customer.email,
        f"Please bring back your {rental.instrument.label}",
        f"Dear {rental.customer.name},\n\n"
        f"the {rental.instrument.label} was due on {rental.due_on:%d.%m.%Y}, {days} days ago.\n"
        f"Each further month costs {rental.instrument.monthly_fee} EUR.\n",
    )


def due_today(rentals: RentalRepository, today: date) -> Iterator[Rental]:
    last_id = 0
    while page := rentals.due_on(today, after_id=last_id, limit=PAGE):
        yield from page
        last_id = page[-1].id


def late(rentals: RentalRepository, now: datetime) -> Iterator[Rental]:
    quiet_since = now - timedelta(days=DAYS_BETWEEN_LETTERS)
    last_id = 0
    while page := rentals.overdue(now.date(), quiet_since, after_id=last_id, limit=PAGE):
        yield from page
        last_id = page[-1].id


def send_letters(rentals: RentalRepository, smtp: smtplib.SMTP, now: datetime) -> int:
    sent = 0
    for rental in due_today(rentals, now.date()):
        try:
            smtp.send_message(last_day_note(rental))
        except smtplib.SMTPRecipientsRefused:
            logger.warning("address refused for rental %s", rental.id)
            continue
        rentals.record_note(rental.id, now.date())
        sent += 1
    for rental in late(rentals, now):
        try:
            smtp.send_message(overdue_letter(rental, now.date()))
        except smtplib.SMTPRecipientsRefused:
            logger.warning("address refused for rental %s", rental.id)
            continue
        rentals.record_letter(rental.id, now)
        sent += 1
    return sent


def main() -> None:
    logging.basicConfig(level=logging.INFO)
    engine = create_engine(os.environ["DATABASE_URL"], pool_pre_ping=True)
    rentals = RentalRepository(sessionmaker(engine))
    with smtplib.SMTP(os.environ["SMTP_HOST"], 587, timeout=20) as smtp:
        smtp.starttls()
        smtp.login(os.environ["SMTP_USER"], os.environ["SMTP_PASSWORD"])
        sent = send_letters(rentals, smtp, datetime.now(UTC))
    logger.info("%s letters sent", sent)


if __name__ == "__main__":
    main()
