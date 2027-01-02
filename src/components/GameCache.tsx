import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Images, Rocket, X, Zap } from "lucide-react";
import { deleteCache, moveCache, NEEDS, size, startCache, stopCache, turnOffCache, useCache, useDoing, type CacheInfo } from "../lib/gameCache";
import { canContinue, canDelete, cardTitle, isChecking, isLeft, isOn, moveQuestion, percent, sidebarLine, speedText } from "../lib/cacheText";
import { ask } from "../lib/ask";
import { grouped } from "../lib/numbers";
import SetRow from "./SetRow";
import "../pages/settings.css";

/** Some room has to stay on the drive. */
const fits = (i: CacheInfo, k: "pictures" | "all") => i.free == null || i.free + i.bytes > NEEDS[k] + 1e9;

function Choices({ info, held, pick }: { info: CacheInfo; held?: boolean; pick: (k: "pictures" | "all") => void }) {
  const one = (k: "pictures" | "all", Icon: typeof Zap, title: string, text: string) => (
    <button className="gc-choice" disabled={held || !fits(info, k)} onClick={() => pick(k)}>
      <b>
        <Icon size={17} /> {title}
      </b>
      <span>{text}</span>
      <small>{fits(info, k) ? `Takes ${size(NEEDS[k])}` : `Needs ${size(NEEDS[k])}, not enough space`}</small>
    </button>
  );
  return (
    <div className="gc-choices">
      {one("all", Zap, "Everything", "Pictures and all 3D models")}
      {one("pictures", Images, "Only pictures", "Textures, icons, and a picture of each model")}
    </div>
  );
}

function ChangeFolder({ info, small }: { info: CacheInfo; small?: boolean }) {
  const doing = useDoing();
  const change = async () => {
    const question = moveQuestion(info, size);
    if (question && (await ask(question)) !== "yes") return;
    const d = await open({ directory: true, title: "Where to keep the preloaded game files" });
    if (typeof d === "string") await moveCache(d);
  };
  return (
    <button className={small ? "small-btn ghost" : ""} disabled={info.running || doing !== null} title={info.running ? "Pause the preload to change it" : undefined} onClick={() => void change()}>
      {doing === "moving" ? "Changing…" : "Change…"}
    </button>
  );
}

const free = (i: CacheInfo) => (i.free != null ? `, ${size(i.free)} free` : "");

/** Asked once, on the first start: preload the game? */
export function CacheAsk() {
  const info = useCache();
  if (!info) return null;
  return (
    <div className="welcome gc-ask" role="dialog" aria-label="Preload the game">
      <div className="welcome-card">
        <Rocket size={32} className="gc-icon" />
        <h1>Make everything open at once?</h1>
        <p className="muted">Deadforge can prepare the game's pictures and models ahead of time. It works in the background while you do other things.</p>
        <Choices info={info} pick={(k) => void startCache(k)} />
        <div className="gc-folder">
          <span title={info.folder}>
            In {info.folder}
            {free(info)}
          </span>
          <ChangeFolder info={info} small />
        </div>
        <button className="ghost" onClick={() => void startCache("off")}>
          Not now
        </button>
      </div>
    </div>
  );
}

/** In the sidebar while it works, and while some of it is left. */
export function CacheStatus({ onClick }: { onClick: () => void }) {
  const line = sidebarLine(useCache(), useDoing());
  if (!line) return null;
  return (
    <button className="gc-status" onClick={onClick} title={line.title}>
      <span className="gc-label">
        <span>{line.label}</span> {line.percent !== undefined && <b>{line.percent}%</b>}
      </span>
      {line.percent !== undefined && (
        <span className="gc-bar">
          <i style={{ width: `${line.percent}%` }} />
        </span>
      )}
    </button>
  );
}

/** Its page in Settings. */
export function CacheSettings() {
  const info = useCache();
  const doing = useDoing();
  const [sure, setSure] = useState(false);
  const [busy, setBusy] = useState(false);
  if (!info) return null;
  const wait = (f: () => Promise<void>) => {
    setBusy(true);
    setSure(false);
    void f().finally(() => setBusy(false));
  };
  const on = isOn(info);
  const left = isLeft(info);
  const checking = isChecking(info, doing);
  const deleting = doing === "deleting";
  const held = busy || (doing !== null && doing !== "checking");
  const folder = (
    <SetRow
      title="Folder"
      text={
        <>
          {info.folder}
          {free(info)}
        </>
      }
    >
      <ChangeFolder info={info} />
    </SetRow>
  );
  const remove = canDelete(info, doing) && (
    <SetRow title="Delete the preloaded files" text={`Frees ${size(info.bytes)}. Deadforge still works, files just take longer to show.`}>
      {sure ? (
        <span className="gc-sure">
          <button className="danger-btn" disabled={held} onClick={() => wait(deleteCache)}>
            Delete {size(info.bytes)}
          </button>
          <button className="icon-btn" aria-label="Keep them" title="Keep them" onClick={() => setSure(false)}>
            <X size={15} />
          </button>
        </span>
      ) : (
        <button disabled={held} onClick={() => setSure(true)}>
          {deleting ? "Deleting…" : "Delete…"}
        </button>
      )}
    </SetRow>
  );
  if (!info.game)
    return (
      <div className="lib-none">
        <b>Deadlock was not found</b>
        <p>There is nothing to preload on this computer.</p>
      </div>
    );
  if (!on)
    return (
      <>
        <p className="gc-intro">Prepare the game's pictures and models once, and they open at once from then on. It works in the background.</p>
        <Choices info={info} held={held} pick={(k) => wait(() => startCache(k))} />
        {folder}
        {remove}
      </>
    );
  return (
    <>
      <section className="gc-now">
        <div>
          <div>
            <h2>{cardTitle(info, doing)}</h2>
            {info.error ? <p className="bad">{info.error}</p> : <p>{((info.running && !checking) || left ? `${grouped(info.done)} of ${grouped(info.total)} done, ` : "Takes ") + size(info.bytes)}</p>}
            {doing === null && info.running && <p>{speedText(info)}</p>}
          </div>
          {deleting ? null : info.running ? (
            <button disabled={busy || doing !== null} onClick={() => wait(stopCache)}>
              Pause
            </button>
          ) : (
            canContinue(info, doing) && (
              <button className="primary" disabled={held} onClick={() => wait(() => startCache())}>
                Continue
              </button>
            )
          )}
        </div>
        {info.running && !deleting && (
          <span className="gc-bar">
            <i style={{ width: `${percent(info)}%` }} />
          </span>
        )}
      </section>
      {info.mode === "pictures" && (
        <SetRow title="3D models too" text={fits(info, "all") ? `Takes about ${size(NEEDS.all)} in all.` : "Not enough free space on this drive."}>
          <button disabled={held || info.running || !fits(info, "all")} onClick={() => wait(() => startCache("all"))}>
            Add them
          </button>
        </SetRow>
      )}
      {folder}
      <SetRow title="Turn off preloading" text="Nothing more is made. What is there already is still used.">
        <button disabled={held} onClick={() => wait(turnOffCache)}>
          {doing === "turning off" ? "Turning off…" : "Turn off"}
        </button>
      </SetRow>
      {remove}
    </>
  );
}
