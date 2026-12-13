"""Made-up order notifier of the Acme shop (acme-no-ai-sample, #458). A messaging client whose
method path looks like a model SDK's: it is not one. "anthropic" appears only in this text."""

from twilio.rest import Client

client = Client()


def notify_shipped(to):
    return client.messages.create(to=to, body="Your Acme order has shipped.")
