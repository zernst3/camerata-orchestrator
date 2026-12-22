import { listTeams } from "@/lib/teams";

export async function GET() {
  try {
    return Response.json(await listTeams());
  } catch (error) {
    const { code } = error as { code?: string };
    console.error("could not list the teams", { code });
    return Response.json(
      { error: { code: "INTERNAL", message: "Please try again." } },
      { status: 500 },
    );
  }
}
