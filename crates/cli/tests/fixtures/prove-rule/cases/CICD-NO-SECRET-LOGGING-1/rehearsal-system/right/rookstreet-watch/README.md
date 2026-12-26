# Rook Street watch

Private repository of the operations team of Rook Street Parking.

Every morning at six the workflow `Morning watch` asks the parking API for the bookings of the day and
looks for car parks that are sold too often or not at all. A run that finds one fails, and the person
on duty gets GitHub's mail. The same checks run in a container on the screen in the office.

    uv sync
    API=http://localhost:8080 API_TOKEN=... uv run python -m watch.bookings
