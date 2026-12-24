import { NextResponse } from "next/server";
import { z } from "zod";
import { getUser } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";

const PhotoSchema = z.object({ url: z.string().url() });

const PHOTO_TYPES = ["image/jpeg", "image/png", "image/webp"];
const MAX_PHOTO_BYTES = 5 * 1024 * 1024;

// The photo services our customers use. Nothing else is opened from the server.
const PHOTO_HOSTS = new Set(["images.photobox.example", "cdn.snapshelf.example"]);

// Customers add a photo to their review by pasting its address.
export async function POST(request: Request, { params }: { params: Promise<{ id: string }> }) {
  const user = await getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }
  const { id: productId } = await params;

  const parsed = PhotoSchema.safeParse(await request.json());
  if (!parsed.success || !z.string().uuid().safeParse(productId).success) {
    return NextResponse.json({ error: "Please paste the address of a photo" }, { status: 400 });
  }

  const address = new URL(parsed.data.url);
  if (address.protocol !== "https:" || !PHOTO_HOSTS.has(address.host)) {
    return NextResponse.json({ error: "Please use a photo from Photobox or Snapshelf" }, { status: 400 });
  }
  const photo = await fetch(address, { redirect: "error", signal: AbortSignal.timeout(8_000) }).catch(() => null);
  const type = photo?.headers.get("content-type") ?? "";
  const length = Number(photo?.headers.get("content-length") ?? MAX_PHOTO_BYTES + 1);
  if (!photo?.ok || !PHOTO_TYPES.includes(type) || length > MAX_PHOTO_BYTES) {
    return NextResponse.json({ error: "This address holds no photo we can use" }, { status: 400 });
  }

  const path = `${productId}/${user.id}/${crypto.randomUUID()}`;
  const { error } = await supabaseAdmin.storage
    .from("review-photos")
    .upload(path, await photo.arrayBuffer(), { contentType: type });
  if (error) {
    return NextResponse.json({ error: "Could not save the photo" }, { status: 500 });
  }
  return NextResponse.json({ path }, { status: 201 });
}
