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
    <label className="shader-toggle" title="Preview painted shadows, rim lighting, outlines and moving glows using the model’s material settings. How bright the light is and what stands behind glass are the preview’s own: in play both come from the place. What depends on the match stands still too: colours and glows that abilities, health or team set stay at the material’s own values. Random flicker, glows on a second set of texture coordinates and the scrolling of see-through patterns stand still. Vertex colours that a mask limits are applied everywhere, and bumps do not thin out unlit surfaces.">
      <input type="checkbox" checked={checked} onChange={event => {
        const value = event.target.checked;
        update(value);
        localStorage.setItem(key, value ? "1" : "0");
      }} />
      Deadlock shader
    </label>
  );
}
