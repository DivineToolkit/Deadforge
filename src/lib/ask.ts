// One question at a time, asked from anywhere and shown by AskBox.
import { useSyncExternalStore } from "react";

export type Choice = { id: string; label: string; primary?: boolean };
export type Question = { title: string; text: string; choices: Choice[] };
type Asked = Question & { answer: (id: string | null) => void };

let queue: Asked[] = [];
const subs = new Set<() => void>();
const put = (q: Asked[]) => {
  queue = q;
  subs.forEach((f) => f());
};

/** The id of the chosen button; null when the question was closed, or `moot` was over first. */
export function ask(q: Question, moot?: Promise<unknown>): Promise<string | null> {
  return new Promise((resolve) => {
    const one: Asked = {
      ...q,
      answer: (id) => {
        put(queue.filter((x) => x !== one));
        resolve(id);
      },
    };
    put([...queue, one]);
    const close = () => queue.includes(one) && one.answer(null);
    moot?.then(close, close);
  });
}

export function useQuestion(): Asked | null {
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => subs.delete(f);
    },
    () => queue[0] ?? null,
  );
}
