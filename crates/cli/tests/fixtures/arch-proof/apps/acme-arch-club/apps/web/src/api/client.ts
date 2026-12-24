/** An answer that says no. `message` is the sentence that the server wrote for the person. */
export class ApiProblem extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

async function call<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const isForm = body instanceof FormData;
  const res = await fetch(`/api${path}`, {
    method,
    headers: body === undefined || isForm ? undefined : { "Content-Type": "application/json" },
    body: body === undefined ? undefined : isForm ? body : JSON.stringify(body),
    signal,
  });
  const text = await res.text();
  const answer = text && res.headers.get("content-type")?.includes("json") ? JSON.parse(text) : undefined;
  if (!res.ok) throw new ApiProblem(res.status, answer?.error ?? "Something went wrong. Please try again.");
  return answer as T;
}

/** Every call to the club's own server goes through here. Paths begin after `/api`. */
export const api = {
  get: <T>(path: string, signal?: AbortSignal) => call<T>("GET", path, undefined, signal),
  post: <T = void>(path: string, body?: unknown) => call<T>("POST", path, body),
  put: <T = void>(path: string, body?: unknown) => call<T>("PUT", path, body),
  patch: <T = void>(path: string, body?: unknown) => call<T>("PATCH", path, body),
  remove: <T = void>(path: string) => call<T>("DELETE", path),
};
