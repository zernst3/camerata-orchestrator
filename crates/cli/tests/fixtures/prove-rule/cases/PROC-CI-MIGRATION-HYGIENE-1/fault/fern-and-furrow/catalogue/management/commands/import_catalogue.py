"""Take over the list that a supplier sent: new seeds, new prices and other sowing months."""

import csv
from collections.abc import Iterator
from pathlib import Path

from django.core.management.base import BaseCommand, CommandError
from django.db import connection, transaction

from catalogue.models import ImportRun, Supplier

COLUMNS = ["code", "name", "latin_name", "price", "sow_from", "sow_until"]


def in_cents(price: str) -> int:
    """`3.5`, `3.50` and `3` are what suppliers write; anything else stops the import."""
    euros, _, rest = price.strip().partition(".")
    if not euros.isdecimal() or len(rest) > 2 or (rest and not rest.isdecimal()):
        raise ValueError(f"{price!r} is no price")
    return int(euros) * 100 + int(rest.ljust(2, "0"))


def rows_of(path: Path) -> Iterator[tuple[str, str, str, int, int, int]]:
    with path.open(encoding="utf-8-sig", newline="") as file:
        reader = csv.DictReader(file)
        if reader.fieldnames != COLUMNS:
            raise CommandError(f"{path.name} needs the columns {', '.join(COLUMNS)}")
        for row in reader:
            try:
                yield (
                    row["code"].strip(),
                    row["name"].strip(),
                    row["latin_name"].strip(),
                    in_cents(row["price"]),
                    int(row["sow_from"]),
                    int(row["sow_until"]),
                )
            except (AttributeError, ValueError) as error:
                raise CommandError(f"{path.name}, line {reader.line_num}: {error}") from error


class Command(BaseCommand):
    help = "Import the CSV file of one supplier into the catalogue."

    def add_arguments(self, parser):
        parser.add_argument("supplier", help="short name of the supplier")
        parser.add_argument("file", type=Path)

    def handle(self, *args, **options):
        try:
            supplier = Supplier.objects.get(short_name=options["supplier"], active=True)
        except Supplier.DoesNotExist as error:
            raise CommandError("no active supplier has this short name") from error

        with transaction.atomic(), connection.cursor() as cursor:
            rows_read = self.load(cursor, options["file"])
            seeds_written = self.merge(cursor, supplier)
            self.take_off_offer(cursor, supplier)
            ImportRun.objects.create(
                supplier=supplier, rows_read=rows_read, seeds_written=seeds_written
            )
        self.stdout.write(f"{supplier}: {rows_read} rows read, {seeds_written} seeds written")

    def load(self, cursor, path: Path) -> int:
        """The file goes into a table of its own first, which is gone when the import ends."""
        cursor.execute(
            """CREATE TEMP TABLE incoming (
                 code text PRIMARY KEY CHECK (char_length(code) BETWEEN 1 AND 40),
                 name text NOT NULL,
                 latin_name text NOT NULL,
                 packet_cents integer NOT NULL,
                 sow_from smallint NOT NULL,
                 sow_until smallint NOT NULL
               ) ON COMMIT DROP"""
        )
        count = 0
        with cursor.copy(
            "COPY incoming (code, name, latin_name, packet_cents, sow_from, sow_until) FROM STDIN"
        ) as copy:
            for row in rows_of(path):
                copy.write_row(row)
                count += 1
        if count == 0:
            raise CommandError(f"{path.name} holds no seeds")
        return count

    def merge(self, cursor, supplier: Supplier) -> int:
        """Seeds are found again by the code that the supplier gives them."""
        cursor.execute("ALTER TABLE catalogue_seed ADD COLUMN IF NOT EXISTS supplier_code text")
        cursor.execute(
            """CREATE UNIQUE INDEX IF NOT EXISTS seed_supplier_code_idx
                 ON catalogue_seed (supplier_id, supplier_code)"""
        )
        cursor.execute(
            """INSERT INTO catalogue_seed (supplier_id, supplier_code, name, latin_name,
                                           packet_cents, sow_from_month, sow_until_month, on_offer)
               SELECT %s, code, name, latin_name, packet_cents, sow_from, sow_until, true
                 FROM incoming
               ON CONFLICT (supplier_id, supplier_code) DO UPDATE
                  SET name = excluded.name,
                      latin_name = excluded.latin_name,
                      packet_cents = excluded.packet_cents,
                      sow_from_month = excluded.sow_from_month,
                      sow_until_month = excluded.sow_until_month,
                      on_offer = true""",
            [supplier.pk],
        )
        return cursor.rowcount

    def take_off_offer(self, cursor, supplier: Supplier) -> None:
        """What the supplier no longer lists stays in the catalogue but can't be bought."""
        cursor.execute(
            """UPDATE catalogue_seed SET on_offer = false
                WHERE supplier_id = %s AND supplier_code IS NOT NULL AND on_offer
                  AND supplier_code NOT IN (SELECT code FROM incoming)""",
            [supplier.pk],
        )
