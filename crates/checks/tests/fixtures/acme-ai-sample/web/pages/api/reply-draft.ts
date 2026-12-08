// The Acme reply draft endpoint: a made-up pages/api route (acme-ai-sample, #786) that imports the
// same shared reply drafter as the button.
import { draftReply } from "../../src/lib/replyDraft";

export default async function handler(req: { body: { text: string } }, res: { json: (v: unknown) => void }) {
  res.json(await draftReply(req.body.text));
}
