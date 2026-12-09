// The Acme assist route: a made-up route handler (acme-ai-sample, #810). Server code: the same
// Gemini client as the help assistant, key and all, ships nothing to the browser.
import { GoogleGenerativeAI } from "@google/generative-ai";

const genAI = new GoogleGenerativeAI(process.env.ACME_GEMINI_KEY ?? ""); // planted: browser-gemini-client-server-twin

export async function POST(req: Request) {
  const { text } = await req.json();
  const model = genAI.getGenerativeModel({ model: "acme-flash-1" });
  const reply = await model.generateContent(text);
  return Response.json({ reply: reply.response.text() });
}
