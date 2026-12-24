// The hero that an effect plays on, for effects that look at one.
import type { OnHero } from "./info";

type Props = { hero: OnHero | null; names: Record<string, string>; choose: (code: string) => void; busy: boolean };

export default function EffectHero({ hero, names, choose, busy }: Props) {
  const heroes = Object.entries(names).sort((a, b) => a[1].localeCompare(b[1]));
  const known = !hero || hero.code in names;
  return (
    <section>
      <h3>The hero it plays on</h3>
      <select className="efx-use" aria-label="The hero it plays on" disabled={busy} value={hero?.code ?? ""} onChange={(e) => choose(e.target.value)}>
        <option value="">Nobody</option>
        {!known && <option value={hero.code}>{hero.code}</option>}
        {heroes.map(([code, name]) => (
          <option key={code} value={code}>
            {name}
          </option>
        ))}
      </select>
      <p className="muted small">
        {hero?.fault
          ? `This hero's model cannot be read, so nobody stands there. ${hero.fault}`
          : hero
            ? "The hero stands still, as the model was built. In the game the effect moves along."
            : "The effect puts something on a hero's body, a bone or a hand. Pick a hero to see where."}
      </p>
    </section>
  );
}
