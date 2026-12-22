import { useEffect } from "react";
import { useQuestion } from "../lib/ask";

/** The open question, over everything else. Escape closes it without an answer. */
export default function AskBox() {
  const q = useQuestion();
  useEffect(() => {
    if (!q) return;
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        q.answer(null);
      } else if (e.ctrlKey || e.metaKey) {
        // No undo, save or open behind the question.
        e.stopPropagation();
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [q]);
  if (!q) return null;
  return (
    <div className="ask-dim">
      <div className="ask-card" role="alertdialog" aria-label={q.title}>
        <h3>{q.title}</h3>
        <p>{q.text}</p>
        <div className="ask-row">
          {q.choices.map((c) => (
            <button key={q.title + c.id} className={c.primary ? "primary" : "ghost"} autoFocus={c.primary} onClick={() => q.answer(c.id)}>
              {c.label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
