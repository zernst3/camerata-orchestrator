import { listTasks } from "@/lib/tasks";

export async function GET() {
  try {
    return Response.json(await listTasks({ limit: 50 }));
  } catch {
    return Response.json(
      { error: { code: "INTERNAL", message: "Please try again." } },
      { status: 500 },
    );
  }
}
