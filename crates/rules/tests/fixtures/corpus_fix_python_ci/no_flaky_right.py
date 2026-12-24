from shop.invoices import Invoice, save_invoice


def test_save_invoice_writes_the_total(tmp_path):
    invoice = Invoice(number="2027-001", total=1250)
    path = save_invoice(invoice, tmp_path)
    assert path.read_text().splitlines()[-1] == "total: 1250"
