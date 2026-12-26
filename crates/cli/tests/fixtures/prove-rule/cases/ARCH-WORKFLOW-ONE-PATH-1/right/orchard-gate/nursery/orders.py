"""Placing an order."""

from datetime import date, timedelta
from uuid import UUID

from sqlalchemy import update
from sqlalchemy.orm import Session

from nursery.models import Order, OrderLine, Tree


class SoldOut(Exception):
    def __init__(self, tree_id: UUID):
        super().__init__("not enough of a tree in stock")
        self.tree_id = tree_id


def next_delivery_day(today: date) -> date:
    """The van drives on Thursdays, and the trees are dug up two days before."""
    earliest = today + timedelta(days=2)
    return earliest + timedelta(days=(3 - earliest.weekday()) % 7)


def place_order(db: Session, customer_id: UUID, pieces: dict[UUID, int]) -> Order:
    """Take the trees out of the stock and save the order, or raise `SoldOut` and save nothing."""
    prices: dict[UUID, int] = {}
    for tree_id in sorted(pieces):
        price_cents = db.scalar(
            update(Tree)
            .where(Tree.id == tree_id, Tree.in_stock >= pieces[tree_id])
            .values(in_stock=Tree.in_stock - pieces[tree_id])
            .returning(Tree.price_cents)
        )
        if price_cents is None:
            db.rollback()
            raise SoldOut(tree_id)
        prices[tree_id] = price_cents
    order = Order(customer_id=customer_id, deliver_on=next_delivery_day(date.today()))
    order.lines = [
        OrderLine(tree_id=tree_id, pieces=count, price_cents=prices[tree_id])
        for tree_id, count in pieces.items()
    ]
    db.add(order)
    db.commit()
    return order
