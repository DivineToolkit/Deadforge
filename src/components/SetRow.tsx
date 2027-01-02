import type { ReactNode } from "react";

/** One setting: what it is, what it does, and its control on the right. */
export default function SetRow({ title, text, children }: { title: string; text?: ReactNode; children?: ReactNode }) {
  return (
    <div className="st-row">
      <div>
        <b>{title}</b>
        {text && <p>{text}</p>}
      </div>
      {children}
    </div>
  );
}
