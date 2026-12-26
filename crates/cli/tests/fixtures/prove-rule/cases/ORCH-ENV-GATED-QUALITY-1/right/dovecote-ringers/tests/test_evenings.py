from datetime import date
from pathlib import Path

from dovecote.app import app
from dovecote.evenings import Evening, calendar, from_day, of_ringer, read

FIRST = Evening(date(2027, 3, 2), "Dovecote", 6, ("Maud", "Percy", "Ines"))
SECOND = Evening(date(2027, 3, 4), "Saint Budoc", 2, ("Maud", "Jory", "Wren"))


def test_missing_and_spare_ringers() -> None:
    assert (FIRST.missing, FIRST.spare) == (3, 0)
    assert (SECOND.missing, SECOND.spare) == (0, 1)


def test_an_evening_stays_until_its_day_is_over() -> None:
    assert from_day([FIRST, SECOND], date(2027, 3, 2)) == [FIRST, SECOND]
    assert from_day([FIRST, SECOND], date(2027, 3, 3)) == [SECOND]


def test_a_ringer_finds_their_evenings_in_any_spelling() -> None:
    assert of_ringer([FIRST, SECOND], "jory") == [SECOND]
    assert of_ringer([FIRST, SECOND], "MAUD") == [FIRST, SECOND]


def test_calendar_starts_at_half_past_seven_in_winter_and_summer() -> None:
    summer = Evening(date(2027, 7, 6), "Dovecote", 6, ())
    text = calendar([SECOND, summer])
    assert "DTSTART:20270304T193000Z\r\n" in text
    assert "DTSTART:20270706T183000Z\r\n" in text
    assert "UID:20270304-saint-budoc@dovecote-ringers.example\r\n" in text


def test_evenings_are_read_in_order(tmp_path: Path) -> None:
    file = tmp_path / "evenings.toml"
    file.write_text(
        '[[evening]]\ndate = 2027-03-04\ntower = "B"\nbells = 5\nringers = []\n'
        '[[evening]]\ndate = 2027-03-02\ntower = "A"\nbells = 6\nringers = ["Maud"]\n'
    )
    assert [evening.tower for evening in read(file)] == ["A", "B"]


def test_page_and_calendar_answer() -> None:
    client = app.test_client()
    assert client.get("/?ringer=Maud").status_code == 200
    assert client.get("/evenings.ics").mimetype == "text/calendar"
