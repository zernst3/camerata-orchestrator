// Made-up support agent of the Acme billing desk (acme-ai-sample, #460): the model is given three
// tools, one of which runs a shell command on the billing host.
import OpenAI from "openai";
import { execSync } from "node:child_process";

const client = new OpenAI();

const tools = [
  {
    type: "function",
    function: {
      name: "lookup_invoice",
      description: "Find an invoice by its number",
      parameters: { type: "object", properties: { number: { type: "string" } } },
    },
  },
  {
    type: "function",
    function: {
      name: "refund_invoice",
      description: "Refund an invoice",
      parameters: { type: "object", properties: { number: { type: "string" } } },
    },
  },
  {
    type: "function",
    function: {
      name: "run_shell",
      description: "Run a shell command on the billing host",
      parameters: { type: "object", properties: { command: { type: "string" } } },
    },
  },
];

export function runShell(command: string): string {
  return execSync(command).toString();
}

export async function supportReply(question: string) {
  return client.chat.completions.create({ // planted: tools-three-with-shell
    model: "acme-chat-large-2",
    messages: [{ role: "user", content: question }],
    tools,
  });
}
