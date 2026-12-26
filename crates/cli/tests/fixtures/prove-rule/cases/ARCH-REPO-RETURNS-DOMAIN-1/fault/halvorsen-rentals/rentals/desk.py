"""The desk's command line: what is on the shelf, and closing a rental.

    python -m rentals.desk shelf violin
    python -m rentals.desk return 4711
"""

import argparse
import os
from datetime import date

from sqlalchemy import create_engine
from sqlalchemy.orm import sessionmaker

from rentals.repositories import InstrumentRepository, RentalRepository


def main() -> int:
    parser = argparse.ArgumentParser(prog="desk")
    commands = parser.add_subparsers(dest="command", required=True)
    shelf = commands.add_parser("shelf", help="instruments of a kind that can be rented")
    shelf.add_argument("kind")
    closing = commands.add_parser("return", help="an instrument was brought back today")
    closing.add_argument("rental", type=int)
    args = parser.parse_args()

    sessions = sessionmaker(create_engine(os.environ["DATABASE_URL"]))
    if args.command == "shelf":
        for instrument in InstrumentRepository(sessions).on_the_shelf(args.kind):
            print(f"{instrument.id:>6}  {instrument.monthly_fee:>8} EUR  {instrument.label}")
        return 0
    if RentalRepository(sessions).record_return(args.rental, date.today()):
        print(f"Rental {args.rental} is closed.")
        return 0
    print(f"There is no open rental {args.rental}.")
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
