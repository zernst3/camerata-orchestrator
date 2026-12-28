import { useEffect, useState, type FormEvent } from "react";

import { BRANCHES, useBasket, type BranchId } from "./basket";

type Product = { id: string; name: string; from: string; priceCents: number; onShelf: number };

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

/** The products with what is on the shelf of one branch. */
function useProducts(branch: BranchId) {
  const [answer, setAnswer] = useState<{ branch: BranchId; products: Product[] | null }>();

  useEffect(() => {
    const left = new AbortController();
    fetch(`/api/branches/${branch}/products`, {
      signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]),
    })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the products answered ${response.status}`);
        setAnswer({ branch, products: (await response.json()) as Product[] });
      })
      .catch(() => {
        if (!left.signal.aborted) setAnswer({ branch, products: null });
      });
    return () => left.abort();
  }, [branch]);

  return answer?.branch === branch ? answer.products : undefined;
}

type BranchSelectProps = { label: string; branch: BranchId; onBranch: (branch: BranchId) => void };

function BranchSelect({ label, branch, onBranch }: BranchSelectProps) {
  return (
    <label>
      {label}
      <select value={branch} onChange={(event) => onBranch(event.target.value as BranchId)}>
        {BRANCHES.map(({ id, name, opens }) => (
          <option key={id} value={id}>
            {name}, open from {opens}
          </option>
        ))}
      </select>
    </label>
  );
}

/** The products of the branch; `undefined` while they are loading and `null` when that failed. */
type Shelves = { products: Product[] | null | undefined };

function ProductList({ products }: Shelves) {
  const add = useBasket((basket) => basket.add);
  if (products === undefined) return <p>Loading the shelves…</p>;
  if (products === null) return <p role="alert">The shelves could not be loaded. Please try again later.</p>;
  return (
    <ul aria-label="Products">
      {products.map(({ id, name, from, priceCents, onShelf }) => (
        <li key={id}>
          <strong>{name}</strong> from {from}, {euros.format(priceCents / 100)}
          {onShelf === 0 ? (
            <span> sold out here today</span>
          ) : (
            <button type="button" onClick={() => add(id)}>
              Add {name}
            </button>
          )}
        </li>
      ))}
    </ul>
  );
}

/** The wish for the packers. It goes into the basket when the customer saves it. */
function PackingNote() {
  const saved = useBasket((basket) => basket.note);
  const setNote = useBasket((basket) => basket.setNote);
  const [text, setText] = useState(saved);
  const [open, setOpen] = useState(false);

  function save(event: FormEvent) {
    event.preventDefault();
    setNote(text.trim());
    setOpen(false);
  }

  if (!open) {
    return (
      <p>
        {saved || "No wish for the packers."}{" "}
        <button
          type="button"
          onClick={() => {
            setText(saved);
            setOpen(true);
          }}
        >
          Change
        </button>
      </p>
    );
  }
  return (
    <form onSubmit={save}>
      <label>
        A wish for the packers
        <textarea value={text} maxLength={300} onChange={(event) => setText(event.target.value)} />
      </label>
      <button>Save</button>
    </form>
  );
}

function Basket({ products }: Shelves) {
  const { items, branch, note, setPieces, setBranch, ordered } = useBasket();
  const [status, setStatus] = useState<"open" | "sending" | "sent" | "failed">("open");
  const lines = items.map((item) => ({ ...item, product: products?.find(({ id }) => id === item.productId) }));
  const total = lines.reduce((sum, { product, pieces }) => sum + (product?.priceCents ?? 0) * pieces, 0);
  const complete = lines.every(({ product }) => product !== undefined);

  async function order() {
    setStatus("sending");
    try {
      const response = await fetch("/api/orders", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ branch, note, items: items.map(({ productId, pieces }) => ({ productId, pieces })) }),
      });
      if (!response.ok) throw new Error(`the order answered ${response.status}`);
      ordered(items, note);
      setStatus("sent");
    } catch {
      setStatus("failed");
    }
  }

  if (items.length === 0) {
    return <p role="status">{status === "sent" ? "Thank you. We are packing your order." : "Your basket is empty."}</p>;
  }
  // The list above says that the shelves are loading or could not be loaded.
  if (!products) return null;
  return (
    <section aria-label="Basket">
      <ul>
        {lines.map(({ productId, product, pieces }) =>
          product ? (
            <li key={productId}>
              {product.name}{" "}
              <button type="button" aria-label={`One ${product.name} less`} onClick={() => setPieces(productId, pieces - 1)}>
                −
              </button>
              {pieces}
              <button type="button" aria-label={`One ${product.name} more`} onClick={() => setPieces(productId, pieces + 1)}>
                +
              </button>{" "}
              {euros.format((product.priceCents * pieces) / 100)}
            </li>
          ) : (
            <li key={productId}>
              Not sold at this branch{" "}
              <button type="button" onClick={() => setPieces(productId, 0)}>
                Take out
              </button>
            </li>
          ),
        )}
      </ul>
      <BranchSelect label="Pick up at" branch={branch} onBranch={setBranch} />
      <PackingNote />
      <button type="button" disabled={status === "sending" || !complete} onClick={() => void order()}>
        Order for {euros.format(total / 100)}
      </button>
      {status === "sent" && <p role="status">Thank you. We are packing your order. This is a new basket.</p>}
      {status === "failed" && <p role="alert">Your order did not reach us. Please try again.</p>}
    </section>
  );
}

export function Shop() {
  const branch = useBasket((basket) => basket.branch);
  const setBranch = useBasket((basket) => basket.setBranch);
  const products = useProducts(branch);
  return (
    <>
      <header>
        <strong>Larder Lane</strong>
        <BranchSelect label="Your branch" branch={branch} onBranch={setBranch} />
      </header>
      <main>
        <h1>On the shelves today</h1>
        <ProductList products={products} />
        <Basket products={products} />
      </main>
    </>
  );
}
