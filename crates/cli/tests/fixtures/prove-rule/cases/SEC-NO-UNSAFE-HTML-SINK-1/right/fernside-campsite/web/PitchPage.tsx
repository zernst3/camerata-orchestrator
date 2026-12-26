import DOMPurify from "dompurify";
import { marked } from "marked";
import { useEffect, useState, type FormEvent } from "react";

type Pitch = {
  slug: string;
  name: string;
  summary: string;
  nightlyCents: number;
  sleeps: number;
  hookup: boolean;
  /** Written by the wardens in the office's text editor, as HTML. Empty when there is no news. */
  notice: string;
};

type Review = {
  id: string;
  guest: string;
  stayedIn: string;
  stars: number;
  /** Kept as the guest typed it into the form below, in Markdown, for lists and links. */
  text: string;
};

const SITE_MAP = {
  image: "/maps/fernside.svg",
  entrance: "Lower gate",
  north: 12,
  metresAcross: 420,
  layers: ["pitches", "water", "electricity"],
};

const LONGEST_REVIEW = 2000;

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });
const month = new Intl.DateTimeFormat("en-IE", {
  month: "long",
  year: "numeric",
  timeZone: "UTC",
});

async function load<T>(path: string, signal: AbortSignal): Promise<T> {
  const answer = await fetch(path, { signal });
  if (!answer.ok) throw new Error(`${path} answered ${answer.status}`);
  return (await answer.json()) as T;
}

/** What the script that draws the map of the site reads when it starts. */
function SiteMapSettings() {
  return (
    <script
      id="site-map-settings"
      type="application/json"
      dangerouslySetInnerHTML={{ __html: JSON.stringify(SITE_MAP).replace(/</g, "\\u003c") }}
    />
  );
}

function Notice({ html }: { html: string }) {
  if (!html) return null;
  return (
    <aside className="notice" aria-label="News from the wardens">
      <h2>News from the wardens</h2>
      <div dangerouslySetInnerHTML={{ __html: DOMPurify.sanitize(html) }} />
    </aside>
  );
}

function PitchFacts({ pitch }: { pitch: Pitch }) {
  return (
    <section>
      <h1>{pitch.name}</h1>
      <p>{pitch.summary}</p>
      <dl>
        <dt>Per night</dt>
        <dd>{euros.format(pitch.nightlyCents / 100)}</dd>
        <dt>Room for</dt>
        <dd>{pitch.sleeps === 1 ? "one person" : `${pitch.sleeps} people`}</dd>
        <dt>Electric hook-up</dt>
        <dd>{pitch.hookup ? "yes" : "no"}</dd>
      </dl>
    </section>
  );
}

function Stars({ count }: { count: number }) {
  return (
    <span role="img" aria-label={`${count} of 5 stars`}>
      {"★".repeat(count)}
      {"☆".repeat(5 - count)}
    </span>
  );
}

function ReviewCard({ review }: { review: Review }) {
  const text = marked.parse(review.text, { async: false });
  return (
    <article className="review">
      <header>
        <strong>{review.guest}</strong> <Stars count={review.stars} />
        <p>Stayed in {month.format(new Date(review.stayedIn))}</p>
      </header>
      <div className="review-text" dangerouslySetInnerHTML={{ __html: DOMPurify.sanitize(text) }} />
    </article>
  );
}

function ReviewForm({ slug, onSaved }: { slug: string; onSaved: (review: Review) => void }) {
  const [text, setText] = useState("");
  const [stars, setStars] = useState(5);
  const [state, setState] = useState<"ready" | "sending" | "signed-out" | "failed">("ready");

  async function send(event: FormEvent) {
    event.preventDefault();
    if (state === "sending") return;
    setState("sending");
    try {
      const answer = await fetch(`/api/pitches/${encodeURIComponent(slug)}/reviews`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ text: text.trim(), stars }),
      });
      if (answer.status === 401) {
        setState("signed-out");
        return;
      }
      if (!answer.ok) throw new Error(`the review was answered with ${answer.status}`);
      onSaved((await answer.json()) as Review);
      setText("");
      setState("ready");
    } catch {
      setState("failed");
    }
  }

  return (
    <form onSubmit={send}>
      <h3>How was your stay?</h3>
      <label>
        Stars
        <select value={stars} onChange={(event) => setStars(Number(event.target.value))}>
          {[5, 4, 3, 2, 1].map((count) => (
            <option key={count} value={count}>
              {count}
            </option>
          ))}
        </select>
      </label>
      <label>
        Your review
        <textarea
          required
          minLength={20}
          maxLength={LONGEST_REVIEW}
          rows={6}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
      </label>
      <button type="submit" disabled={state === "sending"}>
        {state === "sending" ? "Sending…" : "Publish"}
      </button>
      {state === "signed-out" && <p role="alert">Please sign in with your booking again.</p>}
      {state === "failed" && <p role="alert">That didn't work. Your text is still here.</p>}
    </form>
  );
}

/** A pitch in the guests' area, which opens only after signing in with a booking. */
export function PitchPage({ slug }: { slug: string }) {
  const [pitch, setPitch] = useState<Pitch | null>(null);
  const [reviews, setReviews] = useState<Review[]>([]);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const leaving = new AbortController();
    const path = `/api/pitches/${encodeURIComponent(slug)}`;
    setPitch(null);
    setFailed(false);
    Promise.all([
      load<Pitch>(path, leaving.signal),
      load<Review[]>(`${path}/reviews?newest=20`, leaving.signal),
    ])
      .then(([foundPitch, foundReviews]) => {
        setPitch(foundPitch);
        setReviews(foundReviews);
      })
      .catch(() => {
        if (!leaving.signal.aborted) setFailed(true);
      });
    return () => leaving.abort();
  }, [slug]);

  if (failed) return <p role="alert">This pitch can't be shown right now.</p>;
  if (!pitch) return <p>Loading…</p>;

  return (
    <main>
      <SiteMapSettings />
      <PitchFacts pitch={pitch} />
      <Notice html={pitch.notice} />
      <section>
        <h2>What guests say</h2>
        {reviews.length === 0 && <p>Nobody has written about this pitch yet.</p>}
        {reviews.map((review) => (
          <ReviewCard key={review.id} review={review} />
        ))}
        <ReviewForm slug={slug} onSaved={(review) => setReviews((all) => [review, ...all])} />
      </section>
    </main>
  );
}
