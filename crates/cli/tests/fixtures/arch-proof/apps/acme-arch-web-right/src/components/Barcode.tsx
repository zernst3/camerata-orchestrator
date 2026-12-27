import { useEffect, useRef, useState } from "react";
import { fromNet } from "../lib/fromNet";

type Writer = { default: (target: SVGSVGElement, text: string) => void };

/** The number as bars, for the scanner in the post room. The number stands beside it as text. */
export function Barcode({ text }: { text: string }) {
  const target = useRef<SVGSVGElement>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let current = true;
    fromNet<Writer>("jsbarcode", "3.11.6")
      .then((writer) => {
        if (current && target.current) writer.default(target.current, text);
      })
      .catch(() => current && setFailed(true));
    return () => {
      current = false;
    };
  }, [text]);

  if (failed) return <p>The bars could not be drawn.</p>;
  return <svg ref={target} role="img" aria-label={`Invoice number ${text}`} />;
}
