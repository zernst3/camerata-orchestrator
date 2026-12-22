import axios from "axios";

export async function bookParcel(orderId: string) {
  try {
    const { data } = await axios.post(
      "https://api.parcel.example/v1/bookings",
      { reference: orderId },
      { headers: { Authorization: `Bearer ${process.env.PARCEL_API_TOKEN}` }, timeout: 10_000 },
    );
    return data.trackingNumber as string;
  } catch (error) {
    console.error(error);
    throw new Error("could not book the parcel", { cause: error });
  }
}
