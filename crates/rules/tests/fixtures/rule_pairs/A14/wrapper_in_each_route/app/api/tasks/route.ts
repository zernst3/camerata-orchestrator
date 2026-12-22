import { listTasks } from "@/lib/tasks";
import { withErrors } from "@/lib/with-errors";

export const GET = withErrors("tasks.list", async () => Response.json(await listTasks({ limit: 50 })));
