# shop/settings.py
DEBUG = False
ALLOWED_HOSTS = ["shop.example.com"]
SECRET_KEY = os.environ["SECRET_KEY"]

# shop/checkout.py
def report(error):
    print("checkout failed", error)

# vercel.json
{"builds": [{"src": "shop/wsgi.py", "use": "@vercel/python"}]}
