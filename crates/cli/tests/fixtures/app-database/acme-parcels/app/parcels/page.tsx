import { openParcels } from "@/lib/parcels";

export default async function ParcelsPage() {
  const parcels = await openParcels();
  return (
    <ul>
      {parcels.map((parcel) => (
        <li key={parcel.id}>{parcel.receiver}</li>
      ))}
    </ul>
  );
}
