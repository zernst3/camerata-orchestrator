// src/components/BookButton.tsx
export function BookButton({ slotId }: { slotId: string }) {
  const book = useMutation({
    mutationFn: sendBooking,
    onSuccess: () => toast.success("Booked."),
    onError: () => toast.error("The booking was not saved."),
  });
  return <button onClick={() => book.mutate(slotId)}>Book</button>;
}

// src/server/bookings.ts
export async function saveBooking(userId: string, slotId: string) {
  await db.booking.create({ data: { userId, slotId } });
}

// prisma/schema.prisma
model Booking {
  id     String @id @default(uuid())
  userId String
  slotId String
}
