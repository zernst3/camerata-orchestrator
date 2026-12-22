"use client";

import { useEffect, useState } from "react";

export function CartSize({ items }: { items: { id: string }[] }) {
  const [ids, setIds] = useState("");

  useEffect(() => {
    setIds(items.map((item) => item.id).join(", "));
  }, [items]);

  return <p>{ids}</p>;
}
