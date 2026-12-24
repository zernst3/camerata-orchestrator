from datetime import date

from shop.invoices import Invoice


def test_due_date_is_in_this_year():
    invoice = Invoice(number="2027-001", total=1250)
    assert invoice.due_date.year == date.today().year
