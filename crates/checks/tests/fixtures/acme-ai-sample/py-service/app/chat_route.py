"""Made-up chat route of the Acme help desk (acme-ai-sample, #461): it sends the user's message
and a field of the customer record to the model."""

from fastapi import Depends, FastAPI
from openai import OpenAI

from .db import Customer, get_session

app = FastAPI()
client = OpenAI()


@app.post("/chat")
def chat(body: ChatRequest, session=Depends(get_session)):
    customer = session.query(Customer).filter(Customer.id == body.customer_id).first()
    return client.chat.completions.create(
        model="acme-chat-small-3",
        messages=[
            {"role": "system", "content": "You help Acme customers with their orders."},
            {"role": "user", "content": f"{body.message} (reply to {customer.customer_email})"},  # planted: inputs-user-message-and-email
        ],
    )


def list_models():
    return client.models.list()  # planted: no-entry-twin-of-inputs-user-message-and-email
