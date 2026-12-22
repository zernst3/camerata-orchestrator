"use client";

import { useState } from "react";

export function WishlistButton({
  productId,
  initialSaved,
}: {
  productId: string;
  initialSaved: boolean;
}) {
  const [saved, setSaved] = useState(initialSaved);
  const [error, setError] = useState<string | null>(null);

  async function toggle() {
    const previous = saved;
    const next = !saved;
    setSaved(next);
    setError(null);
    const res = await fetch(`/api/wishlist/${productId}`, { method: next ? "PUT" : "DELETE" }).catch(
      () => null
    );
    if (!res?.ok) {
      setSaved(previous);
      setError("That did not save. Please try again.");
    }
  }

  return (
    <span>
      <button type="button" onClick={toggle} aria-pressed={saved}>
        {saved ? "Saved" : "Save for later"}
      </button>
      {error ? <span className="error">{error}</span> : null}
    </span>
  );
}
