export class Refused extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

async function send(path: string, method: "POST" | "PUT", body: unknown): Promise<void> {
  const answer = await fetch(`/api${path}`, {
    method,
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(15_000),
  });
  if (!answer.ok) throw new Refused(answer.status, "The server refused the request.");
}

/** The server answers with the session in a cookie that scripts can't read. */
export function signIn(email: string, password: string): Promise<void> {
  return send("/session", "POST", { email, password });
}

export function saveBoatClass(boatClass: string): Promise<void> {
  return send("/me/boat-class", "PUT", { boatClass });
}

export function sentenceFor(error: unknown): string {
  if (error instanceof Refused && error.status === 401) {
    return "The email address or the password is not right.";
  }
  if (error instanceof Refused && error.status === 429) {
    return "Too many tries. Please wait a few minutes.";
  }
  return "That did not work. Please try again.";
}
