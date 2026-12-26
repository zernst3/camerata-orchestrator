import { createFileRoute } from "@tanstack/react-router";
import { useServerFn } from "@tanstack/react-start";
import { useEffect, useState } from "react";
import { z } from "zod";

import { checkOut, giveToWorkshop } from "../server/shop.functions";

const kept = z.array(
  z.object({
    printId: z.string(),
    title: z.string(),
    pricePence: z.number(),
    quantity: z.number(),
  }),
);
type Line = z.infer<typeof kept>[number];

const KEY = "cobnut-basket";
const pounds = new Intl.NumberFormat("en-GB", { style: "currency", currency: "GBP" });

export const Route = createFileRoute("/basket")({ component: BasketPage });

function readBasket(): Line[] {
  try {
    return kept.parse(JSON.parse(localStorage.getItem(KEY) ?? "[]"));
  } catch {
    return [];
  }
}

function BasketPage() {
  const [lines, setLines] = useState<Line[]>([]);
  const [gift, setGift] = useState("5");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const pay = useServerFn(checkOut);
  const give = useServerFn(giveToWorkshop);

  useEffect(() => setLines(readBasket()), []);

  function keep(next: Line[]) {
    localStorage.setItem(KEY, JSON.stringify(next));
    setLines(next);
  }

  function setQuantity(printId: string, quantity: number) {
    keep(
      lines
        .map((line) => (line.printId === printId ? { ...line, quantity } : line))
        .filter((line) => line.quantity > 0),
    );
  }

  async function open(page: () => Promise<{ url: string }>) {
    setBusy(true);
    setNotice("");
    try {
      const { url } = await page();
      window.location.assign(url);
    } catch {
      setNotice("The payment page could not be opened. Please look at your basket again.");
      setBusy(false);
    }
  }

  const total = lines.reduce((sum, line) => sum + line.pricePence * line.quantity, 0);
  const order = lines.map(({ printId, quantity, pricePence }) => ({ printId, quantity, pricePence }));

  return (
    <main>
      <h1>Your basket</h1>
      <p role="status">{notice}</p>
      <ul>
        {lines.map((line) => (
          <li key={line.printId}>
            {line.title}, {pounds.format(line.pricePence / 100)}
            <button onClick={() => setQuantity(line.printId, line.quantity - 1)}>-</button>
            {line.quantity}
            <button
              disabled={line.quantity >= 10}
              onClick={() => setQuantity(line.printId, line.quantity + 1)}
            >
              +
            </button>
          </li>
        ))}
      </ul>
      <p>Together: {pounds.format(total / 100)}</p>
      <button
        disabled={busy || lines.length === 0}
        onClick={() => void open(() => pay({ data: { lines: order } }))}
      >
        Pay
      </button>
      <h2>Young printers' workshop</h2>
      <label>
        Pounds
        <input type="number" min={2} max={1000} value={gift} onChange={(e) => setGift(e.target.value)} />
      </label>
      <button
        disabled={busy}
        onClick={() => void open(() => give({ data: { pence: Math.round(Number(gift) * 100) } }))}
      >
        Give
      </button>
    </main>
  );
}
