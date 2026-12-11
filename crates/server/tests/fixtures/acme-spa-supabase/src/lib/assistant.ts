// Asks the model provider straight from the browser, with the visitor's pasted key.
export async function askAssistant(question: string, apiKey: string): Promise<string> {
  const response = await fetch("https://api.openai.com/v1/chat/completions", { // planted: browser-calls-model-provider
    method: "POST",
    headers: {
      Authorization: `Bearer ${apiKey}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      model: "acme-chat-model",
      messages: [{ role: "user", content: question }],
    }),
  });
  const body = await response.json();
  return body.choices?.[0]?.message?.content ?? "";
}
