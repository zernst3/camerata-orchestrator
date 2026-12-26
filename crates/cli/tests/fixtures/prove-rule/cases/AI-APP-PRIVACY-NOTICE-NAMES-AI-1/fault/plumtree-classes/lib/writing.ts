import "server-only";

import Anthropic from "@anthropic-ai/sdk";

const apiKey = process.env.ANTHROPIC_API_KEY;
if (!apiKey) {
  throw new Error("ANTHROPIC_API_KEY is missing");
}
const claude = new Anthropic({ apiKey, timeout: 40_000, maxRetries: 1 });

/** Two or three sentences for the printed programme, from the topics of the evenings. */
export function describeCourse(title: string, topics: string[]) {
  return write(
    "Write two or three friendly sentences about an evening class for a printed programme. " +
      "Use the title and the topics and add nothing that isn't there.",
    `Title: ${title}\nTopics:\n${topics.map((topic) => `- ${topic}`).join("\n")}`,
  );
}

async function write(system: string, content: string): Promise<string | undefined> {
  try {
    const answer = await claude.messages.create({
      model: "claude-haiku-5-5",
      max_tokens: 2000,
      system,
      messages: [{ role: "user", content }],
    });
    const text = answer.content.flatMap((part) => (part.type === "text" ? [part.text] : [])).join("");
    return answer.stop_reason === "end_turn" && text ? text : undefined;
  } catch (error) {
    console.error("no text from claude", error instanceof Error ? error.name : "unknown");
    return undefined;
  }
}

export type LearnerMessage = { from: string; sent: string; text: string };

/** What the teacher should know before the evening: who can't come, who is stuck and with what. */
export function digestMessages(course: string, messages: LearnerMessage[]) {
  return write(
    "A teacher reads this five minutes before class. Say in at most eight lines who can't come, " +
      "who has a question and what it is. Name the learners.",
    `Class: ${course}\n\n` +
      messages.map((each) => `${each.from}, ${each.sent}:\n${each.text}`).join("\n\n"),
  );
}
