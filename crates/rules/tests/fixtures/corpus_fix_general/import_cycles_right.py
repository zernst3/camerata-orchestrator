# app/models/customer.py
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from app.models.order import Order


class Customer(Base):
    orders: "list[Order]"

    def display(self):
        return f"{self.name} ({self.city})"


# app/models/order.py
from app.models.customer import Customer


class Order(Base):
    OPEN = "open"
    customer: Customer

    def owner_name(self):
        return self.customer.display()
