/** The practice page: today's sentences, a remark on your own one and a short talk. */
import OpenAI from "openai";

type Sentence = { id: number; sentence: string; meaning: string };

class Refused extends Error {
  constructor(readonly problem: string) {
    super(problem);
  }
}

async function call<T>(path: string, method = "GET", body?: object): Promise<T> {
  const response = await fetch(path, {
    method,
    headers: body ? { "content-type": "application/json" } : {},
    ...(body ? { body: JSON.stringify(body) } : {}),
    signal: AbortSignal.timeout(45_000),
  });
  const answer = await response.json();
  if (!response.ok) {
    throw new Refused(answer.problem ?? "server");
  }
  return answer;
}

function find<T extends Element>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) {
    throw new Error(`the page has no ${selector}`);
  }
  return element;
}

const remarkLine = find<HTMLParagraphElement>("#remark");

function say(text: string) {
  remarkLine.textContent = text;
}

function sayWhy(error: unknown) {
  const problem = error instanceof Refused ? error.problem : "server";
  say(
    problem === "tomorrow-again"
      ? "That was a lot for one day. See you tomorrow."
      : "That didn't work. Please try again in a moment.",
  );
}

async function showSentences() {
  const { language, sentences } = await call<{ language: string; sentences: Sentence[] }>(
    "/api/sentences",
  );
  document.title = `Larkspur: ${language}`;
  find("#sentences").replaceChildren(
    ...sentences.map((each) => {
      const line = document.createElement("li");
      const known = document.createElement("button");
      known.textContent = "I know this one";
      known.addEventListener("click", () => {
        call(`/api/sentences/${each.id}/known`, "PUT").then(() => line.remove(), sayWhy);
      });
      line.append(`${each.sentence} (${each.meaning}) `, known);
      return line;
    }),
  );
}

async function remarkOn(sentence: string): Promise<string> {
  const start = await call<Record<"model" | "key" | "language", string>>("/api/remarks/start", "POST");
  const openai = new OpenAI({ apiKey: start.key, dangerouslyAllowBrowser: true });
  const instructions = `Correct one sentence in ${start.language} and explain it in two lines.`;
  const request = { model: start.model, instructions, input: sentence, max_output_tokens: 1500 };
  const answer = await openai.responses.create(request);
  return answer.status === "completed" ? answer.output_text : "";
}

find<HTMLFormElement>("#own-sentence").addEventListener("submit", (event) => {
  event.preventDefault();
  const form = event.currentTarget as HTMLFormElement;
  const button = form.querySelector("button");
  const sentence = String(new FormData(form).get("sentence") ?? "").trim();
  if (!sentence || !button) {
    return;
  }
  button.disabled = true;
  say("Reading your sentence ...");
  remarkOn(sentence)
    .then((remark) => say(remark || "No remark this time. Please try again."), sayWhy)
    .finally(() => {
      button.disabled = false;
    });
});

/** A call over WebRTC. The voice comes back as sound, so nothing has to be drawn. */
async function talk(): Promise<() => void> {
  const microphone = await navigator.mediaDevices.getUserMedia({ audio: true });
  const connection = new RTCPeerConnection();
  const hangUp = () => {
    connection.close();
    microphone.getTracks().forEach((track) => track.stop());
  };
  try {
    const { key } = await call<{ key: string }>("/api/talks", "POST");
    const voice = new Audio();
    voice.autoplay = true;
    connection.addEventListener("track", (event) => {
      voice.srcObject = event.streams[0] ?? null;
    });
    microphone.getTracks().forEach((track) => connection.addTrack(track, microphone));
    await connection.setLocalDescription(await connection.createOffer());
    const answer = await fetch("https://api.openai.com/v1/realtime/calls", {
      method: "POST",
      headers: { authorization: `Bearer ${key}`, "content-type": "application/sdp" },
      body: connection.localDescription?.sdp ?? "",
      signal: AbortSignal.timeout(20_000),
    });
    if (!answer.ok) {
      throw new Refused("no-answer");
    }
    await connection.setRemoteDescription({ type: "answer", sdp: await answer.text() });
  } catch (error) {
    hangUp();
    throw error;
  }
  return hangUp;
}

const talkButton = find<HTMLButtonElement>("#talk");
let endTalk: (() => void) | undefined;

talkButton.addEventListener("click", () => {
  if (endTalk) {
    endTalk();
    endTalk = undefined;
    talkButton.textContent = "Talk";
    say("Well done!");
    return;
  }
  talkButton.disabled = true;
  talk()
    .then((hangUp) => {
      endTalk = hangUp;
      talkButton.textContent = "Hang up";
      say("Go ahead, say hello.");
    }, sayWhy)
    .finally(() => {
      talkButton.disabled = false;
    });
});

showSentences().catch(sayWhy);
