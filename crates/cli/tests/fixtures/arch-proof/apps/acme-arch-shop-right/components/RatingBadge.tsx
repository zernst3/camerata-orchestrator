// The average rating of a product, as stars out of five. Nothing shows before its first review.
export function RatingBadge({ rating }: { rating: number | null }) {
  if (rating === null) {
    return null;
  }
  return <span className="rating">{rating.toFixed(1)} of 5</span>;
}
