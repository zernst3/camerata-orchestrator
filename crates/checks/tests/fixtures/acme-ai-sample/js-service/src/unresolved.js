// Made-up translator of the Acme help desk (acme-ai-sample, #458): the caller passes the model id,
// so the code does not settle it.
import { Mistral } from "@mistralai/mistralai";

const mistral = new Mistral({ apiKey: process.env.ACME_MISTRAL_KEY });

export async function translate(model, text) {
  await mistral.models.list(); // planted: no-entry-twin-of-unresolved-model-id-parameter
  return mistral.chat.complete({ // planted: unresolved-model-id-parameter
    model,
    messages: [{ role: "user", content: `Translate to French: ${text}` }],
  });
}
