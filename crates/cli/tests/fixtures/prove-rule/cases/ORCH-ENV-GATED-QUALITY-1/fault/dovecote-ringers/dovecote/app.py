from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo

from flask import Flask, Response, render_template_string, request

from dovecote.evenings import calendar, from_day, of_ringer, read

app = Flask(__name__)

# The file comes with the image, so it can't change while the app runs.
EVENINGS = read(Path(__file__).parent.parent / "evenings.toml")

PAGE = """<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<title>Dovecote ringers</title>
<h1>Who rings where</h1>
<form>
  <label for="ringer">Only the evenings of</label>
  <input id="ringer" name="ringer" value="{{ ringer }}">
  <button>Show</button>
</form>
{% if evenings %}
<ul>
  {% for evening in evenings %}
  <li>
    <strong>{{ evening.date.strftime("%A %d %B") }}, {{ evening.tower }}</strong>:
    {{ evening.ringers | join(", ") }}.
    {% if evening.missing %}{{ evening.missing }} more wanted.{% endif %}
    {% if evening.spare %}{{ evening.spare }} will take turns.{% endif %}
  </li>
  {% endfor %}
</ul>
{% else %}
<p>No evenings to show.</p>
{% endif %}
</html>
"""


def coming():
    return from_day(EVENINGS, datetime.now(ZoneInfo("Europe/London")).date())


@app.get("/")
def page() -> str:
    ringer = request.args.get("ringer", "").strip()
    evenings = of_ringer(coming(), ringer) if ringer else coming()
    return render_template_string(PAGE, evenings=evenings, ringer=ringer)


@app.get("/evenings.ics")
def subscription() -> Response:
    return Response(calendar(coming()), mimetype="text/calendar")
