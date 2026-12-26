import { useEffect, useRef, useState } from "react";

const LANGUAGES = [
  { code: "en", name: "English" },
  { code: "nl", name: "Nederlands" },
  { code: "de", name: "Deutsch" },
];

function rememberedLanguage() {
  const stored = window.localStorage.getItem("guide-language");
  return LANGUAGES.some(({ code }) => code === stored) ? stored : "en";
}

/** Tells the museum that a stop was opened. The yearly report counts the visits of each stop. */
function reportVisit(stopId) {
  const visit = new Blob([JSON.stringify({ stopId })], { type: "application/json" });
  navigator.sendBeacon("/api/visits", visit);
}

function minutes(seconds) {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

function useStops(language) {
  const [answer, setAnswer] = useState(null);

  useEffect(() => {
    const left = new AbortController();
    fetch(`/api/stops?language=${language}`, {
      signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]),
    })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the stops answered ${response.status}`);
        setAnswer({ language, stops: await response.json() });
      })
      .catch(() => {
        if (!left.signal.aborted) setAnswer({ language, stops: null });
      });
    return () => left.abort();
  }, [language]);

  if (answer?.language !== language) return { state: "loading", stops: [] };
  if (answer.stops === null) return { state: "failed", stops: [] };
  return { state: "ready", stops: answer.stops };
}

function LanguagePicker({ language, onLanguage }) {
  return (
    <fieldset>
      <legend>Language</legend>
      {LANGUAGES.map(({ code, name }) => (
        <label key={code}>
          <input
            type="radio"
            name="language"
            checked={code === language}
            onChange={() => onLanguage(code)}
          />
          {name}
        </label>
      ))}
    </fieldset>
  );
}

function StopList({ stops, onOpen }) {
  const [words, setWords] = useState("");

  useEffect(() => {
    document.title = "Kelder Museum: audio guide";
  }, []);

  const wanted = words.trim().toLowerCase();
  const shown = stops.filter((stop) => `${stop.number} ${stop.title}`.toLowerCase().includes(wanted));
  return (
    <section aria-label="Stops">
      <label>
        Number or name of the stop
        <input type="search" value={words} onChange={(event) => setWords(event.target.value)} />
      </label>
      {shown.length === 0 && <p>There is no such stop.</p>}
      <ol>
        {shown.map((stop) => (
          <li key={stop.id}>
            <button type="button" onClick={() => onOpen(stop.id)}>
              {stop.number}. {stop.title}, {stop.room}
            </button>
          </li>
        ))}
      </ol>
    </section>
  );
}

/** One stop with its recording. The line under it moves on while the recording plays. */
function StopPlayer({ stop, onNext }) {
  const audio = useRef(null);
  const [heard, setHeard] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [refused, setRefused] = useState(false);

  useEffect(() => {
    document.title = `${stop.number}. ${stop.title} | Kelder Museum`;
  }, [stop.number, stop.title]);

  useEffect(() => {
    reportVisit(stop.id);
  }, [stop.id]);

  async function toggle() {
    setRefused(false);
    if (playing) {
      audio.current.pause();
      return;
    }
    try {
      await audio.current.play();
    } catch (error) {
      // A press on Pause before the recording has started ends play() with this error.
      if (error.name !== "AbortError") setRefused(true);
    }
  }

  return (
    <article>
      <h1>
        {stop.number}. {stop.title}
      </h1>
      <p>{stop.room}</p>
      <audio
        ref={audio}
        src={stop.recording}
        preload="metadata"
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onTimeUpdate={(event) => setHeard(event.currentTarget.currentTime)}
        onEnded={() => setHeard(stop.seconds)}
      />
      <button type="button" onClick={() => void toggle()}>
        {playing ? "Pause" : "Listen"}
      </button>
      <progress aria-label="Heard so far" max={stop.seconds} value={heard} />
      <p>
        {minutes(heard)} of {minutes(stop.seconds)}
      </p>
      {refused && <p role="alert">The recording could not be played. Please try again.</p>}
      <details>
        <summary>Read instead</summary>
        <p>{stop.text}</p>
      </details>
      {onNext && (
        <button type="button" onClick={onNext}>
          Next stop
        </button>
      )}
    </article>
  );
}

export function Guide() {
  const [language, setLanguage] = useState(() => rememberedLanguage());
  const [openId, setOpenId] = useState(null);
  const { state, stops } = useStops(language);

  function chooseLanguage(code) {
    setLanguage(code);
    window.localStorage.setItem("guide-language", code);
  }

  const at = stops.findIndex((stop) => stop.id === openId);
  const next = at >= 0 ? stops[at + 1] : undefined;
  return (
    <main>
      <LanguagePicker language={language} onLanguage={chooseLanguage} />
      {state === "loading" && <p>Loading the guide…</p>}
      {state === "failed" && <p role="alert">The guide could not be loaded. Please ask at the desk.</p>}
      {at >= 0 && (
        <>
          <button type="button" onClick={() => setOpenId(null)}>
            All stops
          </button>
          <StopPlayer
            key={`${language}-${stops[at].id}`}
            stop={stops[at]}
            onNext={next && (() => setOpenId(next.id))}
          />
        </>
      )}
      {state === "ready" && at < 0 && <StopList stops={stops} onOpen={setOpenId} />}
    </main>
  );
}
