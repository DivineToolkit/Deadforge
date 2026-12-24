// Whose use of the effect is played, for the control points that the code of an ability sets.
import type { Ability } from "./tree";
import { useNames, useOf, useText, type Use } from "./uses";

type Props = { uses: Use[]; fault: string | null; chosen: number | undefined; choose: (use: number) => void; abilities: Ability[]; busy: boolean };

export default function EffectUse({ uses, fault, chosen, choose, abilities, busy }: Props) {
  const names = useNames(uses, abilities);
  return (
    <section>
      <h3>As the game uses it</h3>
      {uses.length > 0 && (
        <select className="efx-use" aria-label="Whose use is played" disabled={busy} value={chosen ?? 0} onChange={(e) => choose(Number(e.target.value))}>
          {names.map((n, i) => (
            <option key={i} value={i}>
              {n}
            </option>
          ))}
          <option value={-1}>The file alone</option>
        </select>
      )}
      <p className="muted small">{fault ? `The game's scripts cannot be read, so it plays as its file says. ${fault}` : useText(useOf(uses, chosen), uses.length > 0)}</p>
    </section>
  );
}
