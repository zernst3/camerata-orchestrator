import { useEffect, useEffectEvent, useId, useRef, type ReactNode, type RefObject } from "react";

/** Closes an open box when the person presses outside of it or on Escape. */
export function useDismiss(box: RefObject<HTMLElement | null>, open: boolean, close: () => void) {
  const onDismiss = useEffectEvent(close);
  useEffect(() => {
    if (!open) return;
    const watch = new AbortController();
    const outside = (e: PointerEvent) => !box.current?.contains(e.target as Node) && onDismiss();
    const escape = (e: KeyboardEvent) => e.key === "Escape" && onDismiss();
    document.addEventListener("pointerdown", outside, { signal: watch.signal });
    document.addEventListener("keydown", escape, { signal: watch.signal });
    return () => watch.abort();
  }, [box, open]);
}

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
