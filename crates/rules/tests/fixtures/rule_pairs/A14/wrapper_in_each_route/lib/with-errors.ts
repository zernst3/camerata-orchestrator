import { log } from "./log";

type Handler = (request: Request) => Promise<Response>;

export function withErrors(name: string, handler: Handler): Handler {
  return async (request) => {
    try {
      return await handler(request);
    } catch {
      log.error({ name }, "request failed");
      return Response.json(
        { error: { code: "INTERNAL", message: "Please try again." } },
        { status: 500 },
      );
    }
  };
}
