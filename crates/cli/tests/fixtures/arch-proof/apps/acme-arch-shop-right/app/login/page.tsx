import { LoginForm } from "./LoginForm";

const ORIGIN = "http://shop.invalid";

// Only a path of this shop, never another site. A browser reads "//host", and a backslash
// after the first slash, as another host, so the path is parsed as a browser parses it and must
// keep this origin.
function samePath(next: string | undefined): string | null {
  if (!next) return null;
  try {
    const url = new URL(next, ORIGIN);
    return url.origin === ORIGIN ? `${url.pathname}${url.search}` : null;
  } catch {
    return null;
  }
}

export default async function LoginPage({ searchParams }: { searchParams: Promise<{ next?: string }> }) {
  const { next } = await searchParams;
  const target = samePath(next) ?? "/account";
  return (
    <section>
      <h1>Sign in</h1>
      <LoginForm next={target} />
    </section>
  );
}
