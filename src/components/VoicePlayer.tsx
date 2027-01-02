import { useEffect, useState } from "react";
import { Pause, Play, Repeat, SkipBack, SkipForward, Volume1, Volume2, VolumeX } from "lucide-react";
import type { Player } from "../lib/player";
import HeroFace from "./HeroFace";

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}.${Math.floor((s % 1) * 10)}`;

/** The bar under a list of sounds. Only it is drawn again while a sound plays. */
export default function VoicePlayer({ player }: { player: Player }) {
  const { audio, now, playing, volume } = player;
  const [t, setT] = useState({ at: 0, of: 0 });
  useEffect(() => {
    const a = audio.current;
    if (!a) return;
    const sync = () => setT({ at: a.currentTime, of: isFinite(a.duration) ? a.duration : 0 });
    const on = ["timeupdate", "loadedmetadata", "ended", "seeked"];
    on.forEach((x) => a.addEventListener(x, sync));
    return () => on.forEach((x) => a.removeEventListener(x, sync));
  }, [audio, now]);
  const Loud = volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;
  return (
    <div className="vl-player">
      <button className="icon-btn" onClick={() => player.skip(-1)} disabled={!now} title="Line before" aria-label="Line before">
        <SkipBack size={16} />
      </button>
      <button className="vl-big" onClick={player.toggle} disabled={!now} title={playing ? "Pause (Space)" : "Play (Space)"} aria-label={playing ? "Pause" : "Play"}>
        {playing ? <Pause size={17} /> : <Play size={17} />}
      </button>
      <button className="icon-btn" onClick={() => player.skip(1)} disabled={!now} title="Next line" aria-label="Next line">
        <SkipForward size={16} />
      </button>
      <button className={"icon-btn" + (player.goOn ? " on" : "")} aria-pressed={player.goOn} onClick={() => player.setGoOn(!player.goOn)} title="Keep playing, one line after another" aria-label="Keep playing">
        <Repeat size={15} />
      </button>
      {now && <HeroFace hero={now.hero} size={30} />}
      <span className="vl-now">
        <b>{now ? now.title : "Nothing playing"}</b>
        <small>{now ? now.under : "Double-click a line to hear it"}</small>
      </span>
      <input className="vl-scrub" type="range" aria-label="Position" min={0} max={t.of || 1} step={0.01} value={Math.min(t.at, t.of || 1)} disabled={!now || !t.of} onChange={(e) => audio.current && (audio.current.currentTime = parseFloat(e.target.value))} />
      <span className="vl-time">{clock(t.at)} / {clock(t.of)}</span>
      <Loud size={16} className="muted" aria-hidden />
      <input className="vl-vol" type="range" aria-label="How loud it plays here" title="How loud it plays here. The mod does not change." min={0} max={1} step={0.02} value={volume} onChange={(e) => player.setVolume(+e.target.value)} />
    </div>
  );
}
