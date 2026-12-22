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

  async function toggle() {
    const next = !saved;
    setSaved(next);
    await fetch(`/api/wishlist/${productId}`, { method: next ? "PUT" : "DELETE" });
  }

  return (
    <button type="button" onClick={toggle} aria-pressed={saved}>
      {saved ? "Saved" : "Save for later"}
    </button>
  );
}
