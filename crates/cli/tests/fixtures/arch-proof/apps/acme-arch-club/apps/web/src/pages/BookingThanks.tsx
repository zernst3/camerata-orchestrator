import { useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { ApiProblem, api } from "../api/client";

/** Paylane sends people back to this page. */
export function BookingThanks() {
  const { id = "" } = useParams();
  const [state, setState] = useState<"checking" | "paid" | "waiting">("checking");

  useEffect(() => {
    let shown = true;
    api
      .post(`/bookings/${encodeURIComponent(id)}/paid`)
      .then(() => shown && setState("paid"))
      .catch((err: unknown) => {
        if (!(err instanceof ApiProblem)) console.error(err);
        if (shown) setState("waiting");
      });
    return () => {
      shown = false;
    };
  }, [id]);

  return (
    <>
      <h1>Thank you</h1>
      {state === "checking" && <p className="soft">One moment...</p>}
      {state === "paid" && <p role="status">Your seat is paid. We look forward to seeing you.</p>}
      {state === "waiting" && (
        <p role="status">We are waiting for the payment. Your list of bookings shows when it has arrived.</p>
      )}
      <Link to="/account/bookings">To my bookings</Link>
    </>
  );
}
