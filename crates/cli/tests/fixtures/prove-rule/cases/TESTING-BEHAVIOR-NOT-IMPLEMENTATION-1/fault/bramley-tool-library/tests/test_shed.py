import unittest
from datetime import date
from unittest.mock import create_autospec

from library.shed import Messenger, Shed, ToolNotThere, _shelf_name

MONDAY = date(2026, 5, 4)


class ShedTest(unittest.TestCase):
    def setUp(self):
        self.messenger = create_autospec(Messenger, instance=True)
        self.shed = Shed(self.messenger)

    def test_a_loan_lasts_a_week(self):
        loan = self.shed.lend("ladder", "Priya", MONDAY)

        self.assertEqual(loan.neighbour, "Priya")
        self.assertEqual(loan.due, date(2026, 5, 11))

    def test_a_tool_is_lent_only_once(self):
        self.shed.lend("ladder", "Priya", MONDAY)

        with self.assertRaises(ToolNotThere):
            self.shed.lend("Ladder", "Tomasz", MONDAY)

    def test_the_queue_keeps_the_order_in_which_neighbours_asked(self):
        self.shed.wait_for("hedge trimmer", "Tomasz")
        self.shed.wait_for("hedge trimmer", "Ines")

        self.assertEqual(self.shed.waiting("hedge trimmer"), ["Tomasz", "Ines"])

    def test_asking_twice_keeps_the_place_in_the_queue(self):
        self.shed.wait_for("drill", "Ines")
        self.shed.wait_for("drill", "Priya")

        place = self.shed.wait_for("drill", "Ines")

        self.assertEqual(place, 1)

    def test_a_neighbour_who_gives_up_is_no_longer_in_the_queue(self):
        self.shed.lend("drill", "Tomasz", MONDAY)
        self.shed.wait_for("drill", "Ines")
        self.shed.wait_for("drill", "Priya")

        self.shed.leave_queue("drill", "Ines")

        self.assertEqual(list(self.shed._queues["drill"]), ["Priya"])

    def test_the_next_neighbour_hears_that_the_tool_is_back(self):
        self.shed.lend("drill", "Tomasz", MONDAY)
        self.shed.wait_for("drill", "Ines")
        self.shed.wait_for("drill", "Priya")

        self.shed.bring_back("drill")

        self.messenger.send.assert_called_once_with(
            "Ines", "The drill is back and waits for you."
        )

    def test_the_second_neighbour_hears_when_the_first_gives_up_a_tool_that_is_back(self):
        self.shed.lend("drill", "Tomasz", MONDAY)
        self.shed.wait_for("drill", "Ines")
        self.shed.wait_for("drill", "Priya")
        self.shed.bring_back("drill")

        self.shed.leave_queue("drill", "Ines")

        self.messenger.send.assert_called_with("Priya", "The drill is back and waits for you.")

    def test_nobody_gets_a_message_when_nobody_waits(self):
        self.shed.lend("drill", "Tomasz", MONDAY)

        self.shed.bring_back("drill")

        self.messenger.send.assert_not_called()

    def test_a_tool_is_kept_for_the_first_in_the_queue(self):
        self.shed.wait_for("ladder", "Ines")

        with self.assertRaises(ToolNotThere):
            self.shed.lend("ladder", "Priya", MONDAY)
        self.assertEqual(self.shed.lend("ladder", "Ines", MONDAY).neighbour, "Ines")

    def test_a_tool_is_overdue_from_the_day_after_its_last(self):
        loan = self.shed.lend("ladder", "Priya", MONDAY)

        self.assertEqual(self.shed.overdue(date(2026, 5, 11)), {})
        self.assertEqual(self.shed.overdue(date(2026, 5, 12)), {"ladder": loan})


class ShelfNameTest(unittest.TestCase):
    def test_spelling_at_the_counter_does_not_matter(self):
        self.assertEqual(_shelf_name("  Hedge   TRIMMER "), "hedge trimmer")


if __name__ == "__main__":
    unittest.main()
