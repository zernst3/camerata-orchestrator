import { listProjects } from "@/lib/projects";
import { withErrors } from "@/lib/with-errors";

export const GET = withErrors("projects.list", async () =>
  Response.json(await listProjects({ limit: 50 })),
);
