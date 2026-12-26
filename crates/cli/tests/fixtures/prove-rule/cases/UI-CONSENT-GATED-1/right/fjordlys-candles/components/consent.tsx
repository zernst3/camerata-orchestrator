"use client";

import Script from "next/script";
import { type ReactNode, createContext, useContext, useEffect, useState } from "react";

export interface Choice {
  statistics: boolean;
  marketing: boolean;
}

const KEY = "fjordlys-cookie-choice";
const NOTHING: Choice = { statistics: false, marketing: false };
const TRACKER_COOKIES = /^(_ga|_gid|_fbp|_fbc)/;

const ConsentContext = createContext<Choice>(NOTHING);

/** What the visitor has agreed to. Everything is off until a choice was made. */
export function useConsent(): Choice {
  return useContext(ConsentContext);
}

function storedChoice(): Choice | null {
  try {
    const stored = JSON.parse(localStorage.getItem(KEY) ?? "null") as Partial<Choice> | null;
    return stored && { statistics: stored.statistics === true, marketing: stored.marketing === true };
  } catch {
    return null;
  }
}

function removeTrackerCookies(): void {
  const site = location.hostname.replace(/^www\./, "");
  for (const cookie of document.cookie.split("; ")) {
    const name = cookie.split("=")[0] ?? "";
    if (TRACKER_COOKIES.test(name)) {
      document.cookie = `${name}=; Max-Age=0; path=/`;
      document.cookie = `${name}=; Max-Age=0; path=/; domain=.${site}`;
    }
  }
}

export function ConsentProvider({ children }: { children: ReactNode }) {
  const [choice, setChoice] = useState<Choice | null>(null);
  const [asking, setAsking] = useState(false);

  useEffect(() => {
    const stored = storedChoice();
    setChoice(stored);
    setAsking(stored === null);
  }, []);

  function choose(next: Choice) {
    const before = choice ?? NOTHING;
    localStorage.setItem(KEY, JSON.stringify(next));
    setAsking(false);
    if ((before.statistics && !next.statistics) || (before.marketing && !next.marketing)) {
      removeTrackerCookies();
      // A tracker that already runs in this page only stops with a new page.
      location.reload();
      return;
    }
    setChoice(next);
  }

  return (
    <ConsentContext.Provider value={choice ?? NOTHING}>
      {children}
      {asking ? (
        <section className="consent" aria-label="Cookies">
          <p>
            With your agreement under the GDPR we count visits and show you our candles on other
            sites. The cart and your sign-in work without it.
          </p>
          <button type="button" onClick={() => choose({ statistics: true, marketing: true })}>Agree to all</button>
          <button type="button" onClick={() => choose({ statistics: true, marketing: false })}>
            Only statistics
          </button>
          <button type="button" onClick={() => choose(NOTHING)}>Decline all</button>
        </section>
      ) : (
        <button type="button" className="consent-again" onClick={() => setAsking(true)}>
          Cookie choice
        </button>
      )}
    </ConsentContext.Provider>
  );
}

export function Statistics({ measurementId }: { measurementId: string }) {
  const { statistics } = useConsent();
  if (!statistics) return null;
  return (
    <>
      <Script src={`https://www.googletagmanager.com/gtag/js?id=${measurementId}`} />
      <Script id="statistics">
        {`window.dataLayer = window.dataLayer || [];
          function gtag(){dataLayer.push(arguments);}
          gtag('js', new Date());
          gtag('config', '${measurementId}');`}
      </Script>
    </>
  );
}
