export async function register() {
  if (process.env.NEXT_RUNTIME === "nodejs") {
    // Fails the start when a required setting is missing.
    await import("./lib/env");
  }
}

export async function onRequestError(
  error: unknown,
  request: { path: string; method: string },
  context: { routePath: string; routeType: string }
) {
  const { reportError } = await import("./lib/report-error");
  await reportError(error, { path: request.path, method: request.method, route: context.routePath });
}
