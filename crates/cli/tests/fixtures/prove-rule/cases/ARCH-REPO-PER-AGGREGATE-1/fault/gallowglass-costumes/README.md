# Gallowglass Costumes

The counter program of the costume shop: what hangs on the rails, who has hired what and what has to
be packed today. The screens at the counter talk to this server and the staff sign in with the
shop's own login.

    pip install -r requirements.txt
    uvicorn shop.app:app --port 8000

It needs `DATABASE_URL`, `LOGIN_ISSUER` and `LOGIN_AUDIENCE`.
