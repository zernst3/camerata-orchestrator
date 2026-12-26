"""Seats and holds."""

from alembic import op

revision = "0001"
down_revision = None
branch_labels = None
depends_on = None


def upgrade() -> None:
    op.execute(
        """CREATE TABLE concerts (
             id uuid PRIMARY KEY,
             title text NOT NULL,
             starts_at timestamptz NOT NULL)"""
    )
    op.execute(
        """CREATE TABLE seats (
             concert_id uuid NOT NULL REFERENCES concerts (id),
             seat text NOT NULL,
             PRIMARY KEY (concert_id, seat))"""
    )
    op.execute(
        """CREATE TABLE holds (
             hold_id uuid NOT NULL,
             concert_id uuid NOT NULL,
             seat text NOT NULL,
             held_until timestamptz NOT NULL,
             PRIMARY KEY (concert_id, seat),
             FOREIGN KEY (concert_id, seat) REFERENCES seats (concert_id, seat))"""
    )


def downgrade() -> None:
    op.execute("DROP TABLE holds")
    op.execute("DROP TABLE seats")
    op.execute("DROP TABLE concerts")
