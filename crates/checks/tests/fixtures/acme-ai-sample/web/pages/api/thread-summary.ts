// The Acme thread summary endpoint: a made-up pages/api route (acme-ai-sample, #786).
import { summarizeThread } from "../../src/lib/threadSummary";

export default async function handler(req: { body: { text: string } }, res: { json: (v: unknown) => void }) {
  res.json(await summarizeThread(req.body.text));
}
