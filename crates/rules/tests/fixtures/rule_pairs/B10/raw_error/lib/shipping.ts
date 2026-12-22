import axios from "axios";
import { log } from "./log";

export async function bookParcel(orderId: string) {
  try {
    const { data } = await axios.post(
      "https://api.parcel.example/v1/bookings",
      { reference: orderId },
      { headers: { Authorization: `Bearer ${process.env.PARCEL_API_TOKEN}` }, timeout: 10_000 },
    );
    return data.trackingNumber as string;
  } catch (error) {
    log.error({ config: (error as { config?: unknown }).config, orderId }, "could not book");
    throw new Error("could not book the parcel", { cause: error });
  }
}
