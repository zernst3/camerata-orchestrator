import { useState } from "react";
import { useAction } from "./useAction";

/** One switch of the page "About me": its value, how to change it and what happened. */
export function useSetting(name: "newsletter", start: boolean) {
  const [value, setValue] = useState(start);
  const [message, setMessage] = useState<string | null>(null);
  const change = useAction(async (next: boolean) => {
    setMessage(null);
    await new Promise((done) => setTimeout(done, 300));
    setValue(next);
    setMessage(`Your choice for the ${name} was saved.`);
  });
  return { value, change, message };
}
