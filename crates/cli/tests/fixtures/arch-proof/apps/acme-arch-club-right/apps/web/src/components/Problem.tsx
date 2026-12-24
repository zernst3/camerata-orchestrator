/** The sentence that tells a person what went wrong, read out by screen readers. */
export function Problem({ text }: { text: string | null }) {
  return text ? (
    <p className="problem" role="alert">
      {text}
    </p>
  ) : null;
}
