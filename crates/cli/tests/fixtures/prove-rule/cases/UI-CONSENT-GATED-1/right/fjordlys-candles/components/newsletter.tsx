"use client";

import Script from "next/script";
import { type FormEvent, useEffect, useState } from "react";
import { useConsent } from "@/components/consent";

const PIXEL_ID = process.env.NEXT_PUBLIC_META_PIXEL_ID;
const DRAFT_KEY = "fjordlys-newsletter-draft";

declare global {
  interface Window {
    fbq?: (action: "track", event: "Lead") => void;
  }
}

/** Keeps what was typed while the visitor looks at another page of the shop. */
function useDraft() {
  const [email, setEmail] = useState("");
  useEffect(() => {
    setEmail(sessionStorage.getItem(DRAFT_KEY) ?? "");
  }, []);
  function change(next: string) {
    setEmail(next);
    sessionStorage.setItem(DRAFT_KEY, next);
  }
  function clear() {
    setEmail("");
    sessionStorage.removeItem(DRAFT_KEY);
  }
  return { email, change, clear };
}

/** The sign-up in the footer of every page. */
export function Newsletter() {
  const draft = useDraft();
  const { marketing } = useConsent();
  const [status, setStatus] = useState<"idle" | "sending" | "sent" | "failed">("idle");

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (status === "sending") return;
    setStatus("sending");
    try {
      const answer = await fetch("/api/newsletter", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email: draft.email }),
      });
      if (!answer.ok) throw new Error(`newsletter answered ${answer.status}`);
      draft.clear();
      setStatus("sent");
      window.fbq?.("track", "Lead");
    } catch {
      setStatus("failed");
    }
  }

  return (
    <section aria-labelledby="newsletter">
      <h2 id="newsletter">New scents, four times a year</h2>
      <form onSubmit={submit}>
        <label htmlFor="newsletter-email">Email address</label>
        <input
          id="newsletter-email"
          type="email"
          required
          value={draft.email}
          onChange={(event) => draft.change(event.target.value)}
        />
        <button type="submit" disabled={status === "sending"}>
          Sign up
        </button>
      </form>
      {status === "sent" && <p role="status">Look into your inbox to confirm the address.</p>}
      {status === "failed" && <p role="alert">That didn&apos;t work. Please try again.</p>}
      {marketing && PIXEL_ID && (
        <Script id="meta-pixel" strategy="afterInteractive">
          {`!function(f,b,e,v,n,t,s){if(f.fbq)return;n=f.fbq=function(){n.callMethod?
            n.callMethod.apply(n,arguments):n.queue.push(arguments)};if(!f._fbq)f._fbq=n;
            n.push=n;n.loaded=!0;n.version='2.0';n.queue=[];t=b.createElement(e);t.async=!0;
            t.src=v;s=b.getElementsByTagName(e)[0];s.parentNode.insertBefore(t,s)}(window,
            document,'script','https://connect.facebook.net/en_US/fbevents.js');
            fbq('init', '${PIXEL_ID}');
            fbq('track', 'PageView');`}
        </Script>
      )}
    </section>
  );
}
