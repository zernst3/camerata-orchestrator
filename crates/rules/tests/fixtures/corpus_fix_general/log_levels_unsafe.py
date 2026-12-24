# api/orders.py
@router.post("/orders")
async def create_order(order: OrderIn, db: Session = Depends(get_db)):
    try:
        return save_order(db, order)
    except IntegrityError as e:
        print("order", e)
        raise HTTPException(409, "This order already exists")


# api/invoices.py
@router.post("/invoices/{id}/send")
async def send_invoice(id: int):
    try:
        await mailer.send(id)
    except MailError as e:
        print(e)
        raise HTTPException(502, "The invoice couldn't be sent")
