import { cookies } from "next/headers";
import { NextResponse } from "next/server";

const clubApi = process.env.CLUB_API_URL;

async function askClub(path: string, init: RequestInit = {}) {
  const session = (await cookies()).get("club_session")?.value;
  if (!session) {
    return NextResponse.json({ problem: "Please sign in first." }, { status: 401 });
  }
  try {
    const answer = await fetch(`${clubApi}/v1${path}`, {
      ...init,
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${session}`,
      },
      cache: "no-store",
      signal: AbortSignal.timeout(8_000),
    });
    return NextResponse.json(await answer.json(), { status: answer.status });
  } catch (error) {
    console.error("the club server did not answer", error);
    return NextResponse.json({ problem: "The club server did not answer." }, { status: 502 });
  }
}

export async function GET() {
  return askClub("/bookings");
}

export async function POST(request: Request) {
  const body = await request.json().catch(() => null);
  if (typeof body?.boatId !== "string" || typeof body?.startsOn !== "string") {
    return NextResponse.json({ problem: "Choose a boat and a day." }, { status: 400 });
  }
  return askClub("/bookings", {
    method: "POST",
    body: JSON.stringify({ boatId: body.boatId, startsOn: body.startsOn }),
  });
}
