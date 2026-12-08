// Made-up order notifier of the Acme shop (acme-no-ai-sample, #458). A messaging client whose
// method path looks like a model SDK's: it is not one.
import Twilio from "twilio";

const client = new Twilio();

export async function notifyShipped(to: string) {
  return client.messages.create({ to, body: "Your Acme order has shipped." });
}
