"""Where the desk writes down what went wrong."""

from datetime import datetime


def note(what: str, why: object = "") -> None:
    """One line for each thing. Whoever looks after the server reads them in the morning."""
    print(f"{datetime.now():%H:%M:%S} {what} {why}")
