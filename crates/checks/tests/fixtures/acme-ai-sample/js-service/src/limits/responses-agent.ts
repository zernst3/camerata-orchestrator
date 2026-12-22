// The Acme parts agent: made-up (acme-ai-sample, #382), written the way the Responses API names the
// conversation. Nothing ends the loop but the model.
import OpenAI from "openai";

const client = new OpenAI();

export async function runParts(question, tools, use) {
  const input = [{ role: "user", content: question }];
  while (true) {
    const reply = await client.responses.create({ model: "acme-chat-large-2", input, tools, max_output_tokens: 900 }); // planted: limits-agent-over-responses
    input.push(...reply.output);
    const calls = reply.output.filter((item) => item.type === "function_call");
    if (!calls.length) return reply.output_text;
    for (const call of calls) {
      input.push({ type: "function_call_output", call_id: call.call_id, output: await use(call) });
    }
  }
}
