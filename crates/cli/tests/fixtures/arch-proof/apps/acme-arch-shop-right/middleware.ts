import { NextResponse, type NextRequest } from "next/server";
import { createServerClient, type CookieOptions } from "@supabase/ssr";
import { env } from "@/lib/env";

const READS = new Set(["GET", "HEAD", "OPTIONS"]);

// Customers are known by a cookie, so whatever changes something has to come from our own pages.
function comesFromElsewhere(request: NextRequest) {
  const own = `//${request.headers.get("host")}`;
  return !READS.has(request.method) && !request.headers.get("origin")?.endsWith(own);
}

export async function middleware(request: NextRequest) {
  const path = request.nextUrl.pathname;
  const isApi = path.startsWith("/api/");
  if (isApi && comesFromElsewhere(request)) {
    return NextResponse.json({ error: "This request did not come from the shop" }, { status: 403 });
  }
  // The rest of the API is open or asks for the customer itself.
  if (isApi && !path.startsWith("/api/admin")) {
    return NextResponse.next({ request });
  }

  let response = NextResponse.next({ request });

  const supabase = createServerClient(
    env.NEXT_PUBLIC_SUPABASE_URL,
    env.NEXT_PUBLIC_SUPABASE_ANON_KEY,
    {
      cookies: {
        getAll() {
          return request.cookies.getAll();
        },
        setAll(cookiesToSet: { name: string; value: string; options: CookieOptions }[]) {
          cookiesToSet.forEach(({ name, value }) => request.cookies.set(name, value));
          response = NextResponse.next({ request });
          cookiesToSet.forEach(({ name, value, options }) =>
            response.cookies.set(name, value, options)
          );
        },
      },
    }
  );

  const {
    data: { user },
  } = await supabase.auth.getUser();

  if (!user) {
    if (isApi) {
      return NextResponse.json({ error: "Not signed in" }, { status: 401 });
    }
    return NextResponse.redirect(new URL(`/login?next=${encodeURIComponent(path)}`, request.url));
  }

  if (path.startsWith("/admin") || path.startsWith("/api/admin")) {
    if (user.app_metadata?.role !== "admin") {
      if (isApi) {
        return NextResponse.json({ error: "Forbidden" }, { status: 403 });
      }
      return NextResponse.redirect(new URL("/", request.url));
    }
  }

  return response;
}

export const config = {
  matcher: ["/account/:path*", "/admin/:path*", "/api/:path*"],
};
