import { useEffect, useState } from "react";
import { NavLink } from "react-router-dom";

/** The envelope at the top of every page, with the number of messages that nobody has read yet. */
export function Envelope({ start }: { start: number }) {
  const [unread, setUnread] = useState(start);

  useEffect(() => {
    const source = new EventSource("/api/live/unread");
    source.addEventListener("unread", (event) => setUnread(Number(event.data)));
    return () => source.close();
  }, []);

  return <NavLink to="/messages">Messages{unread > 0 ? ` (${unread})` : ""}</NavLink>;
}
