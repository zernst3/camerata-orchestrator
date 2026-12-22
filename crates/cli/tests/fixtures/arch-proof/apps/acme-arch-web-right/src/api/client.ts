const API_URL: string = import.meta.env.VITE_API_URL;
if (!API_URL) {
  throw new Error("VITE_API_URL is not set for this build");
}

export const SESSION_ENDED = "acme:session-ended";

export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

type Options = {
  method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  body?: unknown;
  signal?: AbortSignal;
};

export async function apiFetch<T>(path: string, options: Options = {}): Promise<T> {
  const response = await fetch(`${API_URL}${path}`, {
    method: options.method ?? "GET",
    credentials: "include",
    headers: options.body === undefined ? undefined : { "content-type": "application/json" },
    body: options.body === undefined ? undefined : JSON.stringify(options.body),
    signal: options.signal,
  });
  if (response.status === 204) {
    return undefined as T;
  }
  // Read as text first: a cancelled request still throws its AbortError here, and a body that is
  // not JSON is an error, never an empty answer.
  const text = await response.text();
  let data: { error?: string } = {};
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      throw new ApiError(response.status, `The server answered ${response.status} with no JSON`);
    }
  }
  if (!response.ok) {
    if (response.status === 401 && !path.startsWith("/api/session") && path !== "/api/users/me") {
      // The session ended while the app was open: the session provider shows the sign in.
      window.dispatchEvent(new Event(SESSION_ENDED));
    }
    throw new ApiError(response.status, data.error ?? `The server answered ${response.status}`);
  }
  return data as T;
}
