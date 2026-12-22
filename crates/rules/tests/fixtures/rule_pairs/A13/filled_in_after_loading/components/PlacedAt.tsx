"use client";

import { useEffect, useState } from "react";

export function PlacedAt({ iso }: { iso: string }) {
  const [label, setLabel] = useState("");

  useEffect(() => {
    setLabel(new Date(iso).toLocaleString());
  }, [iso]);

  return <time dateTime={iso}>{label}</time>;
}
