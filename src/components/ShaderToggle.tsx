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

export default function ShaderToggle() {
  const checked = useDeadlockShader();
  return (
    <label className="shader-toggle" title="Preview painted shadows, rim lighting and outlines using the model’s material settings. The outlines’ darkness and colour are approximate.">
      <input type="checkbox" checked={checked} onChange={event => {
        const value = event.target.checked;
        update(value);
        localStorage.setItem(key, value ? "1" : "0");
      }} />
      Deadlock shader
    </label>
  );
}
