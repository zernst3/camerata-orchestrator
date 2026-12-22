import { readFile } from "node:fs/promises";
import { join } from "node:path";

const TERMS = join(process.cwd(), "content", "terms.md");

export async function GET() {
  try {
    const text = await readFile(TERMS, "utf8");
    return new Response(text, { headers: { "content-type": "text/markdown; charset=utf-8" } });
  } catch (error) {
    console.error(error);
    return Response.json(
      { error: { code: "INTERNAL", message: "Please try again." } },
      { status: 500 },
    );
  }
}
