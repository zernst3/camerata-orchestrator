"use client";

import { useEffect, useState } from "react";
import { countUnread } from "@/lib/client-api";

export function UnreadBadge() {
  const [count, setCount] = useState(0);

  useEffect(() => {
    const timer = setInterval(async () => {
      try {
        setCount(await countUnread());
      } catch {
        // The next round asks again in 30 seconds, and the last count stays until then.
      }
    }, 30_000);
    return () => clearInterval(timer);
  }, []);

  return <span>{count}</span>;
}
