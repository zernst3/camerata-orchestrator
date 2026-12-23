import { readFile } from "node:fs/promises";
import path from "node:path";
import { NextResponse } from "next/server";

const MANUALS = path.join(process.cwd(), "manuals");

// The product pages link to the manual of a product, for everybody.
export async function GET(_request: Request, { params }: { params: Promise<{ name: string }> }) {
  const { name } = await params;
  const manual = await readFile(path.join(MANUALS, name)).catch(() => null);
  if (!manual) {
    return NextResponse.json({ error: "There is no such manual" }, { status: 404 });
  }
  return new NextResponse(new Uint8Array(manual), { headers: { "Content-Type": "text/plain; charset=utf-8" } });
}
