// A part's settings as the file stores them: numbers, ranges, curves, gradients and textures.
import { fieldName } from "./classes";
import type { TextureInfo } from "./info";
import { cssColor, cssGradient, curvePath, digits, lineOf, measured, textureIndex, type CurveKey, type Setting, type Shown, type Unit } from "./settings";
import TextureThumb from "./TextureThumb";

export type Textures = { session: number | null; list: TextureInfo[] };

export default function Settings({ settings, textures }: { settings: Setting[]; textures: Textures }) {
  if (!settings.length) return <p className="muted small">The file sets nothing here: it runs with the engine's usual values.</p>;
  return (
    <dl className="efx-settings">
      {settings.map((s) => (
        <Row key={s.field} name={fieldName(s.field)} field={s.field} value={s.value} unit={s.unit} textures={textures} />
      ))}
      {settings.some((s) => s.unit === "spin") && <p className="muted small">The engine turns particles about 6.3 times as fast as the number in the file says.</p>}
    </dl>
  );
}

function Row({ name, field, value, unit, textures }: { name: string; field?: string; value: Shown; unit?: Unit; textures: Textures }) {
  const line = lineOf(value, unit);
  const wide = line == null && !["color", "input", "gradient"].includes(value.kind);
  return (
    <div className={wide ? "wide" : undefined}>
      <dt title={field}>{name}</dt>
      <dd>{line ?? <Value value={value} unit={unit} textures={textures} />}</dd>
    </div>
  );
}

function Value({ value, unit, textures }: { value: Shown; unit?: Unit; textures: Textures }) {
  switch (value.kind) {
    case "color":
      return (
        <span className="efx-swatch">
          <i style={{ background: cssColor(value.color) }} />
          {value.color.slice(0, 3).join(", ")}
          {value.color[3] < 255 && `, ${digits((value.color[3] / 255) * 100)}% opaque`}
        </span>
      );
    case "gradient":
      return (
        <>
          <span className="efx-gradient" role="img" aria-label={`Colours: ${value.stops.map(([, c]) => c.slice(0, 3).join(" ")).join(", then ")}`}>
            <i style={{ background: cssGradient(value.stops) }} />
          </span>
          {value.from && <span className="muted">by {value.from}</span>}
        </>
      );
    case "input":
      return (
        <>
          {value.curve && <Curve keys={value.curve} cut={value.cut} unit={unit} />}
          <span className="muted">by {[value.from, value.map].filter(Boolean).join(", ")}</span>
        </>
      );
    case "file": {
      const i = textureIndex(value.name, textures.list);
      const t = textures.list[i];
      return (
        <span className="efx-file">
          {t && <TextureThumb session={textures.session} index={i} info={t} />}
          <span>
            {value.name || "none"}
            {t && <span className="muted">{textureFacts(t)}</span>}
          </span>
        </span>
      );
    }
    case "group":
      return <Settings settings={value.fields} textures={textures} />;
    case "list":
      return (
        <dl className="efx-settings">
          {value.items.slice(0, 32).map((v, i) => (
            <Row key={i} name={String(i + 1)} value={v} textures={textures} />
          ))}
          {value.items.length > 32 && <p className="muted small">and {value.items.length - 32} more</p>}
        </dl>
      );
    default:
      return null;
  }
}

/** "256 × 256, 4 sequences, 32 pictures" */
export function textureFacts(t: TextureInfo): string {
  if (t.error) return t.error;
  const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
  return [`${t.width} × ${t.height}`, t.sequences > 0 && count(t.sequences, "sequence"), t.frames > 1 && count(t.frames, "picture")].filter(Boolean).join(", ");
}

const [W, H] = [120, 32];
function Curve({ keys, cut, unit }: { keys: CurveKey[]; cut?: [number, number]; unit?: Unit }) {
  const { path, x, y } = curvePath(keys, W, H, cut);
  return (
    <span className="efx-curve">
      <svg viewBox={`-2 -2 ${W + 4} ${H + 4}`} width={W} height={H} role="img" aria-label={`Curve from ${digits(keys[0]?.[1] ?? 0)} to ${digits(keys[keys.length - 1]?.[1] ?? 0)}`}>
        <path d={path} />
      </svg>
      <span className="muted">
        {measured([[y[0]], [y[1]]], unit)} over {measured([[x[0]], [x[1]]])}
      </span>
    </span>
  );
}
