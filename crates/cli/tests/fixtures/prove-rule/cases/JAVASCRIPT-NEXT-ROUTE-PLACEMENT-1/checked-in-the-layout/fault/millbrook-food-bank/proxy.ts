import { clerkMiddleware } from "@clerk/nextjs/server";

export default clerkMiddleware();

export const config = {
  // Everything but the files that Next.js builds and the pictures in public/.
  matcher: ["/((?!_next/static|_next/image|pictures/|favicon.ico).*)"],
};
