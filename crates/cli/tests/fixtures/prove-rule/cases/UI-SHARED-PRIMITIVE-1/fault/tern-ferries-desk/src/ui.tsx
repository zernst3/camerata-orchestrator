import { useId, useRef, type ReactNode } from "react";

type ButtonProps = { children: ReactNode; onClick: () => void; busy?: boolean; kind?: "main" | "quiet" };

export function Button({ children, onClick, busy = false, kind = "quiet" }: ButtonProps) {
  return (
    <button type="button" className={`button ${kind}`} disabled={busy} aria-busy={busy} onClick={onClick}>
      {children}
    </button>
  );
}

type QuestionProps = { title: string; children: ReactNode; yes: string; onYes: () => void };

/** Asks before something that can't be taken back. The browser's own dialog keeps the focus inside. */
export function Question({ title, children, yes, onYes }: QuestionProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useId();
  return (
    <>
      <Button onClick={() => dialog.current?.showModal()}>{title}</Button>
      <dialog ref={dialog} aria-labelledby={heading}>
        <h2 id={heading}>{title}</h2>
        {children}
        <form method="dialog">
          <button className="button quiet">Back</button>
          <button className="button main" onClick={onYes}>
            {yes}
          </button>
        </form>
      </dialog>
    </>
  );
}
