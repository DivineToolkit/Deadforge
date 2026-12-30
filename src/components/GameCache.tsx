import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, Images, Rocket, X, Zap } from "lucide-react";
import { deleteCache, moveCache, NEEDS, size, startCache, stopCache, turnOffCache, useCache, useDoing, type CacheInfo } from "../lib/gameCache";
import { canContinue, canDelete, cardTitle, isChecking, isLeft, isOn, moveQuestion, percent, sidebarLine, speedText } from "../lib/cacheText";
import { ask } from "../lib/ask";
import { grouped } from "../lib/numbers";

/** Some room has to stay on the drive. */
const fits = (i: CacheInfo, k: "pictures" | "all") => i.free == null || i.free + i.bytes > NEEDS[k] + 1e9;

function Choices({ info, held, pick }: { info: CacheInfo; held?: boolean; pick: (k: "pictures" | "all") => void }) {
  const one = (k: "pictures" | "all", Icon: typeof Zap, title: string, text: string) => (
    <button className={"welcome-choice" + (k === "all" ? " primary-choice" : "")} disabled={held || !fits(info, k)} onClick={() => pick(k)}>
      <Icon size={20} />
      <b>{title}</b>
      <span>{text}</span>
      <span className="gc-need">{fits(info, k) ? `${size(NEEDS[k])} on this drive` : `Needs ${size(NEEDS[k])}, not enough space`}</span>
    </button>
  );
  return (
    <div className="welcome-choices">
      {one("all", Zap, "Everything", "Pictures of every file, and every 3D model ready to open")}
      {one("pictures", Images, "Only pictures", "Pictures of every texture, icon and model")}
    </div>
  );
}

function ChangeFolder({ info }: { info: CacheInfo }) {
  const doing = useDoing();
  const change = async () => {
    const question = moveQuestion(info, size);
    if (question && (await ask(question)) !== "yes") return;
    const d = await open({ directory: true, title: "Where to keep the preloaded game files" });
    if (typeof d === "string") await moveCache(d);
  };
  return (
    <button className="small-btn ghost" disabled={info.running || doing !== null} onClick={() => void change()}>
      <FolderOpen size={13} /> {doing === "moving" ? "Changing…" : "Change folder…"}
    </button>
  );
}

function Where({ info }: { info: CacheInfo }) {
  return (
    <p className="gc-where muted small">
      {info.free != null && <b>{size(info.free)} free in</b>}
      <span title={info.folder}>{info.folder}</span>
      <ChangeFolder info={info} />
    </p>
  );
}

/** Asked once, on the first start: preload the game? */
export function CacheAsk() {
  const info = useCache();
  if (!info) return null;
  return (
    <div className="welcome gc-ask" role="dialog" aria-label="Preload the game">
      <div className="welcome-card">
        <Rocket size={34} className="gc-icon" />
        <h1>Make everything load instantly?</h1>
        <p className="muted">Deadforge can prepare the game's files once and keep them on this computer. It works in the background, so you can start right away. How long it takes depends on this computer.</p>
        <Choices info={info} pick={(k) => void startCache(k)} />
        <Where info={info} />
        <button className="ghost" onClick={() => void startCache("off")}>
          Not now
        </button>
        <p className="muted small">You can change this later in Settings.</p>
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

/** The card in Settings. */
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
  const remove = canDelete(info, doing) && (
    <div className="set-row">
      <div className="set-text">
        <b>Delete the preloaded files</b>
        <span title={info.folder}>Frees {size(info.bytes)}. Deadforge still works, files just take longer to show.</span>
      </div>
      {sure ? (
        <span className="gc-sure">
          <button className="danger-btn" disabled={held} onClick={() => wait(deleteCache)}>
            Delete {size(info.bytes)}
          </button>
          <button aria-label="Keep them" title="Keep them" onClick={() => setSure(false)}>
            <X size={14} />
          </button>
        </span>
      ) : (
        <button disabled={held} onClick={() => setSure(true)}>
          {deleting ? "Deleting…" : "Delete…"}
        </button>
      )}
    </div>
  );
  return (
    <section className="set-card" id="game-cache">
      <h2>Instant loading</h2>
      {!info.game ? (
        <p className="muted">Deadlock was not found on this computer, so there is nothing to preload.</p>
      ) : !on ? (
        <>
          <p className="muted">Prepare the game's files once and keep them on this computer, so pictures and models show at once.</p>
          <Choices info={info} held={held} pick={(k) => wait(() => startCache(k))} />
          <Where info={info} />
          {remove}
        </>
      ) : (
        <>
          <div className="set-row">
            <div className="set-text">
              <b>{cardTitle(info, doing)}</b>
              <span>
                {info.error ?? ((info.running && !checking) || left ? `${grouped(info.done)} of ${grouped(info.total)} done · ` : "Takes ") + size(info.bytes)}
              </span>
              {doing === null && info.running && <span>{speedText(info)}</span>}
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
          {info.mode === "pictures" && (
            <div className="set-row">
              <div className="set-text">
                <b>Preload the 3D models too</b>
                <span>{fits(info, "all") ? `Takes about ${size(NEEDS.all)} in total.` : "Not enough free space on this drive."}</span>
              </div>
              <button disabled={held || info.running || !fits(info, "all")} onClick={() => wait(() => startCache("all"))}>
                Add models
              </button>
            </div>
          )}
          <div className="set-row">
            <div className="set-text">
              <b>Folder</b>
              <span>{info.folder}</span>
              {info.running && <span>Pause the preload to change it.</span>}
            </div>
            <ChangeFolder info={info} />
          </div>
          <div className="set-row">
            <div className="set-text">
              <b>Turn off preloading</b>
              <span>Nothing more is made. What is already made stays, and is still used.</span>
            </div>
            <button disabled={held} onClick={() => wait(turnOffCache)}>
              {doing === "turning off" ? "Turning off…" : "Turn off"}
            </button>
          </div>
          {remove}
        </>
      )}
    </section>
  );
}
