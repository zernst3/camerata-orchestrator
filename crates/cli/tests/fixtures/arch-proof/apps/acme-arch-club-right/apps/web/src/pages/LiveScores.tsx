import { useEffect, useState } from "react";

interface Score {
  match: string;
  home: number;
  away: number;
}

/** The scores of all matches that are played right now. */
export function LiveScores() {
  const [scores, setScores] = useState<Record<string, Score>>({});
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    const source = new EventSource("/api/live/scores");
    source.addEventListener("score", (event) => {
      const score: Score = JSON.parse(event.data);
      setScores((old) => ({ ...old, [score.match]: score }));
    });
    source.addEventListener("notice", (event) => setNotice(JSON.parse(event.data)));
    return () => source.close();
  }, []);

  const matches = Object.values(scores);
  return (
    <>
      <h1>Live scores</h1>
      {notice && <p role="status">{notice}</p>}
      {matches.length === 0 && <p className="soft">The next point will show up here.</p>}
      <ul className="cards">
        {matches.map((score) => (
          <li key={score.match} className="card">
            <h2>{score.match}</h2>
            <p>
              {score.home} : {score.away}
            </p>
          </li>
        ))}
      </ul>
    </>
  );
}
