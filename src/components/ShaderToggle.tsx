import { useSyncExternalStore } from "react";

const key = "df.preview.deadlockShader";
const listeners = new Set<() => void>();
let enabled = localStorage.getItem(key) === "1";

function update(value: boolean) {
  enabled = value;
  listeners.forEach(fn => fn());
}
window.addEventListener("storage", event => {
  if (event.key === key) update(event.newValue === "1");
});

function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => { listeners.delete(fn); };
}
export function useDeadlockShader() {
  return useSyncExternalStore(subscribe, () => enabled);
}

/** Turns the game's light on or off in every model view. */
export function setDeadlockShader(value: boolean) {
  update(value);
  localStorage.setItem(key, value ? "1" : "0");
}

export const SHADER_TIP = "Deadlock shader: light models about as the game does: light on characters, rim light, outlines, glass and moving glows. How bright it gets is a guess, because in a match that depends on the map.";

export default function ShaderToggle() {
  const checked = useDeadlockShader();
  return (
    <label className="shader-toggle" title={SHADER_TIP}>
      <input type="checkbox" checked={checked} onChange={event => setDeadlockShader(event.target.checked)} />
      Deadlock shader
    </label>
  );
}
