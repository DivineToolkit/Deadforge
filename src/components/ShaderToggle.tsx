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
    <label className="shader-toggle" title="Preview the game’s light on characters, rim light, outlines, glass and moving glows from the model’s material settings. The look is approximate: the brightness of the light and what shows through empty glass are guesses, because in a match they depend on the map. Colours and glows that abilities, health or team change keep the material’s own values. Random flicker, glows on a second set of texture coordinates and scrolling see-through patterns stand still. Vertex colours limited by a mask are applied everywhere, and bumps do not thin out unlit surfaces.">
      <input type="checkbox" checked={checked} onChange={event => {
        const value = event.target.checked;
        update(value);
        localStorage.setItem(key, value ? "1" : "0");
      }} />
      Deadlock shader
    </label>
  );
}
