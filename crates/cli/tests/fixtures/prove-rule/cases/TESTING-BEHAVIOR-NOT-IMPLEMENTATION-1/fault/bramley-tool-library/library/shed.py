"""Who has which tool of the shed, and who waits for it."""

from collections import deque
from dataclasses import dataclass
from datetime import date, timedelta
from typing import Protocol

LOAN = timedelta(days=7)


class Messenger(Protocol):
    """Sends a text message to a neighbour."""

    def send(self, neighbour: str, text: str) -> None: ...


@dataclass(frozen=True)
class Loan:
    neighbour: str
    due: date


class ToolNotThere(Exception):
    """Somebody else has the tool, or nobody has it who could bring it back."""


def _shelf_name(tool: str) -> str:
    """One spelling for each tool, however it was typed at the counter."""
    return " ".join(tool.lower().split())


class Shed:
    def __init__(self, messenger: Messenger) -> None:
        self._messenger = messenger
        self._loans: dict[str, Loan] = {}
        self._queues: dict[str, deque[str]] = {}

    def lend(self, tool: str, neighbour: str, today: date) -> Loan:
        """Hands the tool out, or raises when somebody else has it or comes first."""
        name = _shelf_name(tool)
        if name in self._loans:
            raise ToolNotThere(f"{name} is out")
        queue = self._queues.get(name)
        if queue:
            if queue[0] != neighbour:
                raise ToolNotThere(f"{name} is kept for somebody else")
            queue.popleft()
        loan = Loan(neighbour=neighbour, due=today + LOAN)
        self._loans[name] = loan
        return loan

    def wait_for(self, tool: str, neighbour: str) -> int:
        """Puts the neighbour into the queue and returns the place in it, the first one is 1."""
        queue = self._queues.setdefault(_shelf_name(tool), deque())
        if neighbour not in queue:
            queue.append(neighbour)
        return queue.index(neighbour) + 1

    def waiting(self, tool: str) -> list[str]:
        """Who waits for the tool, the next one first."""
        return list(self._queues.get(_shelf_name(tool), ()))

    def leave_queue(self, tool: str, neighbour: str) -> None:
        """Takes the neighbour out. If the tool was kept for them, the next one hears about it."""
        name = _shelf_name(tool)
        queue = self._queues.get(name)
        if not queue or neighbour not in queue:
            return
        was_next = queue[0] == neighbour
        queue.remove(neighbour)
        if was_next and name not in self._loans:
            self._tell_next(name)

    def bring_back(self, tool: str) -> None:
        """Takes the tool back and tells the neighbour who comes next."""
        name = _shelf_name(tool)
        if name not in self._loans:
            raise ToolNotThere(f"{name} was not lent")
        del self._loans[name]
        self._tell_next(name)

    def _tell_next(self, name: str) -> None:
        queue = self._queues.get(name)
        if queue:
            self._messenger.send(queue[0], f"The {name} is back and waits for you.")

    def overdue(self, today: date) -> dict[str, Loan]:
        return {tool: loan for tool, loan in self._loans.items() if loan.due < today}
