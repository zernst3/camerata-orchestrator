import { useEffect, useState, type ChangeEvent, type FormEvent } from "react";

import { PlantPhoto } from "./PlantPhoto";

export type Plant = {
  id: string;
  name: string;
  latinName: string;
  photo: string | null;
  potLitres: number;
  priceCents: number;
  light: "shade" | "half shade" | "sun";
};
export type BasketLine = { plant: Plant; pots: number };

const MAX_PHOTO_BYTES = 8 * 1024 * 1024;

const pounds = new Intl.NumberFormat("en-GB", { style: "currency", currency: "GBP" });

function price(cents: number): string {
  return pounds.format(cents / 100);
}

export function PlantList({ plants, onOpen }: { plants: Plant[]; onOpen: (plant: Plant) => void }) {
  const [light, setLight] = useState<Plant["light"] | "any">("any");
  const shown = plants.filter((plant) => light === "any" || plant.light === light);
  return (
    <section aria-label="Plants">
      <label>
        Light
        <select value={light} onChange={(event) => setLight(event.target.value as typeof light)}>
          <option value="any">Any</option>
          <option value="shade">Shade</option>
          <option value="half shade">Half shade</option>
          <option value="sun">Sun</option>
        </select>
      </label>
      {shown.length === 0 && <p>We have no plants for this light at the moment.</p>}
      <ul className="plants">
        {shown.map((plant) => (
          <li key={plant.id}>
            <button type="button" onClick={() => onOpen(plant)}>
              <PlantPhoto photo={plant.photo} alt="" width={240} height={300} />
              <strong>{plant.name}</strong>
              <span>
                {plant.potLitres} l pot, {price(plant.priceCents)}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

type PlantPageProps = { plant: Plant; similar: Plant[]; onAdd: (plant: Plant, pots: number) => void };

export function PlantPage({ plant, similar, onAdd }: PlantPageProps) {
  const [pots, setPots] = useState(1);
  return (
    <article>
      <PlantPhoto photo={plant.photo} alt={`${plant.name} in its pot`} width={640} height={800} first />
      <h1>{plant.name}</h1>
      <p>
        <em>{plant.latinName}</em>, likes {plant.light}
      </p>
      <label>
        Pots
        <input
          type="number"
          min={1}
          max={50}
          value={pots}
          onChange={(event) => setPots(Math.min(50, Math.max(1, Math.trunc(event.target.valueAsNumber) || 1)))}
        />
      </label>
      <button type="button" onClick={() => onAdd(plant, pots)}>
        Add for {price(plant.priceCents * pots)}
      </button>
      {similar.length > 0 && (
        <aside aria-label="Similar plants">
          {similar.map((other) => (
            <figure key={other.id}>
              <PlantPhoto photo={other.photo} alt="" width={96} height={96} />
              <figcaption>{other.name}</figcaption>
            </figure>
          ))}
        </aside>
      )}
    </article>
  );
}

type BasketProps = { lines: BasketLine[]; onRemove: (plantId: string) => void; onOrder: () => void };

export function Basket({ lines, onRemove, onOrder }: BasketProps) {
  const total = lines.reduce((sum, line) => sum + line.plant.priceCents * line.pots, 0);
  if (lines.length === 0) return <p>Your basket is empty.</p>;
  return (
    <section aria-label="Basket">
      <ul className="basket">
        {lines.map(({ plant, pots }) => (
          <li key={plant.id}>
            <img
              className="basket-photo"
              src={plant.photo ? `https://photos.fernhollow-nursery.example/${encodeURIComponent(plant.photo)}` : "/leaf.svg"}
              alt=""
              width={96}
              height={96}
            />
            <span>
              {pots} × {plant.name}
            </span>
            <span>{price(plant.priceCents * pots)}</span>
            <button type="button" onClick={() => onRemove(plant.id)}>
              Remove {plant.name}
            </button>
          </li>
        ))}
      </ul>
      <p>Plants together: {price(total)}. Delivery is added in the next step.</p>
      <button type="button" onClick={onOrder}>
        Go to delivery
      </button>
    </section>
  );
}

/** A customer sends a photo of a plant that isn't well, and the gardeners answer by email. */
export function AskTheGardener() {
  const [picked, setPicked] = useState<{ file: File; preview: string }>();
  const [status, setStatus] = useState<"open" | "sending" | "sent" | "failed" | "too large">("open");

  useEffect(() => {
    if (!picked) return;
    return () => URL.revokeObjectURL(picked.preview);
  }, [picked]);

  function pick(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (file && file.size > MAX_PHOTO_BYTES) {
      setPicked(undefined);
      setStatus("too large");
      return;
    }
    setPicked(file && { file, preview: URL.createObjectURL(file) });
    setStatus("open");
  }

  async function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!picked || status === "sending") return;
    const form = new FormData(event.currentTarget);
    form.set("photo", picked.file);
    setStatus("sending");
    try {
      const response = await fetch("/api/questions", { method: "POST", body: form });
      setStatus(response.ok ? "sent" : "failed");
    } catch {
      setStatus("failed");
    }
  }

  if (status === "sent") return <p role="status">Thank you. A gardener answers within two days.</p>;
  return (
    <form onSubmit={(event) => void send(event)}>
      <h2>Ask the gardener</h2>
      <label>
        Your email address
        <input name="email" type="email" autoComplete="email" required />
      </label>
      <label>
        A photo of the plant
        <input
          type="file"
          accept="image/jpeg,image/png,image/webp"
          disabled={status === "sending"}
          onChange={pick}
          required
        />
      </label>
      {picked && (
        <img className="picked" src={picked.preview} alt="The photo you picked" width={240} height={300} />
      )}
      {status === "too large" && <p role="alert">Please pick a photo of at most 8 MB.</p>}
      <label>
        What have you noticed?
        <textarea name="question" required maxLength={2000} />
      </label>
      <button disabled={!picked || status === "sending"}>Send to the gardener</button>
      {status === "failed" && <p role="alert">Your question could not be sent. Please try again.</p>}
    </form>
  );
}
