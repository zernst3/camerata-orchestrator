import type { getReviews } from "@/lib/catalog";
import { formatDate } from "@/lib/format";

type Review = Awaited<ReturnType<typeof getReviews>>[number];

export function Reviews({ reviews }: { reviews: Review[] }) {
  if (reviews.length === 0) {
    return <p>No reviews yet.</p>;
  }

  return (
    <section>
      <h2>Reviews</h2>
      <ul>
        {reviews.map((review) => (
          <li key={review.id}>
            <strong>{"\u2605".repeat(review.rating)}</strong> {review.body}
            <small> {formatDate(review.created_at)}</small>
          </li>
        ))}
      </ul>
    </section>
  );
}
