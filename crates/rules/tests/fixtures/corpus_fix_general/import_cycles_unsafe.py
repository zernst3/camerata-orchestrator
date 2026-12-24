# app/models/customer.py
from app.models.order import Order


class Customer(Base):
    def open_orders(self):
        return [o for o in self.orders if o.status == Order.OPEN]


# app/models/order.py
from app.models.customer import Customer


class Order(Base):
    OPEN = "open"

    def owner_name(self):
        return Customer.display(self.customer)
