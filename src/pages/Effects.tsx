import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, Loader2 } from "lucide-react";
import { closeEffect, listEffects, openEffect } from "../effects/api";
import EffectList from "../effects/EffectList";
import EffectReport from "../effects/EffectReport";
import EffectStage from "../effects/EffectStage";
import type { EffectInfo } from "../effects/info";
import { effectFiles, effectName, type EffectFile } from "../effects/list";
import { heroCode, useHeroNames } from "../lib/heroes";
import "../effects/effects.css";

/** Play one effect of the game by the game's own rules, and see what it is made of. */
export default function Effects({ active, epoch }: { active: boolean; epoch: number }) {
  const names = useHeroNames();
  const [list, setList] = useState<{ mod_files: string[]; game_files: string[] } | null>(null);
  const [files, setFiles] = useState<EffectFile[]>([]);
  const [listFault, setListFault] = useState<string | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [info, setInfo] = useState<EffectInfo | null>(null);
  const [fault, setFault] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** The effects a child was opened from. */
  const [trail, setTrail] = useState<string[]>([]);
  // Once allowed, other random numbers are fine for every effect until the app closes.
  const inexact = useRef(false);
  const turn = useRef(0);
  const session = useRef<number | null>(null);

  const open = useCallback(async (path: string) => {
    const mine = ++turn.current;
    setPicked(path);
    setBusy(true);
    setFault(null);
    try {
      const got = await openEffect(path, inexact.current);
      if (mine !== turn.current) return;
      session.current = got.session;
      setInfo(got);
    } catch (e) {
      if (mine !== turn.current) return;
      session.current = null;
      setInfo(null);
      setFault(String(e));
    }
    setBusy(false);
  }, []);

  useEffect(() => {
    let live = true;
    listEffects().then(
      (l) => live && (setList(l), setListFault(null)),
      (e) => live && (setList(null), setListFault(String(e))),
    );
    return () => void (live = false);
  }, [epoch]);
  useEffect(() => {
    if (!list) return setFiles([]);
    const heroOf = (folder: string) => {
      for (const part of folder.split("/")) {
        const name = names[heroCode(part, names)];
        if (name) return name;
      }
    };
    setFiles(effectFiles(list, heroOf));
  }, [list, names]);

  // Another mod, or an edit made on another page: the open effect may have changed.
  const old = useRef(false);
  const [edits, setEdits] = useState(0);
  useEffect(() => {
    const changed = () => {
      old.current = true;
      setEdits((n) => n + 1);
    };
    window.addEventListener("df-edits", changed);
    return () => window.removeEventListener("df-edits", changed);
  }, []);
  useEffect(() => void (old.current = true), [epoch]);
  useEffect(() => {
    if (!active || !old.current) return;
    old.current = false;
    if (picked) void open(picked);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, epoch, edits]);
  useEffect(
    () => () => {
      turn.current++;
      if (session.current != null) void closeEffect(session.current).catch(() => {});
    },
    [],
  );

  const pick = (path: string) => {
    setTrail([]);
    void open(path);
  };
  return (
    <div className="efx">
      {listFault ? (
        <div className="efx-list">
          <p className="efx-none vfx-err">{listFault}</p>
        </div>
      ) : list ? (
        <EffectList files={files} picked={picked} onPick={pick} />
      ) : (
        <div className="efx-list">
          <p className="efx-none muted">
            <Loader2 size={13} className="spin" /> Reading the game's effects…
          </p>
        </div>
      )}
      <div className="efx-main">
        {picked && (
          <header className="efx-head">
            {trail.length > 0 && (
              <button
                className="small-btn"
                onClick={() => {
                  const back = trail[trail.length - 1];
                  setTrail(trail.slice(0, -1));
                  void open(back);
                }}
              >
                <ArrowLeft size={13} /> {effectName(trail[trail.length - 1])}
              </button>
            )}
            <h1>{effectName(picked)}</h1>
            {info && !busy && <span className={"efx-badge " + (info.exact ? "exact" : "not")}>{info.exact ? "Exact" : "Not exact"}</span>}
            {busy && <Loader2 size={15} className="spin" />}
            <span className="muted small efx-path">{picked}</span>
          </header>
        )}
        {fault ? (
          <div className="empty-page">
            <div className="empty-card">
              <h1>This effect cannot be opened</h1>
              <p>{fault}</p>
            </div>
          </div>
        ) : info ? (
          <EffectStage info={info} active={active} busy={busy} />
        ) : (
          !picked && (
            <div className="empty-page">
              <div className="empty-card">
                <h1>Effects</h1>
                <p>Pick an effect on the left to watch it play by the game's own rules and to see which emitters, operators and renderers it is made of.</p>
                <p className="muted small">Where the preview cannot follow the game yet, it says so and names the part. Nothing here changes your mod.</p>
              </div>
            </div>
          )
        )}
      </div>
      {info && !fault && (
        <EffectReport
          key={info.path}
          info={info}
          busy={busy}
          playAnyway={() => {
            inexact.current = true;
            void open(info.path);
          }}
          open={(path) => {
            setTrail([...trail, info.path]);
            void open(path);
          }}
        />
      )}
    </div>
  );
}
