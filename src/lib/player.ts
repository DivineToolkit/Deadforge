import { useEffect, useRef, useState } from "react";

/** One sound to play: `id` names the row it is of. */
export type Track = { id: string; clip: string; title: string; under: string; hero: string | null };

const VOLUME = "df.voice.volume";

/** The one sound that plays, and what comes after it. `load` reads a track's MP3. */
export function usePlayer(load: (t: Track) => Promise<ArrayBuffer>) {
  const audio = useRef<HTMLAudioElement | null>(null);
  const [now, setNow] = useState<Track | null>(null);
  const [playing, setPlaying] = useState(false);
  const [error, setError] = useState("");
  const [goOn, setGoOn] = useState(false);
  const [volume, setVolume] = useState(() => Number(localStorage.getItem(VOLUME) ?? 0.9));
  /** `through` plays the whole list, whatever `goOn` says. */
  const queue = useRef<{ list: Track[]; at: number; through: boolean }>({ list: [], at: 0, through: false });
  const turn = useRef(0);
  const url = useRef<string | null>(null);

  const start = async (i: number) => {
    const t = queue.current.list[i];
    const a = audio.current;
    if (!t || !a) return;
    queue.current.at = i;
    const mine = ++turn.current;
    setError("");
    setNow(t);
    try {
      const buf = await load(t);
      if (mine !== turn.current) return; // another one was started meanwhile
      if (url.current) URL.revokeObjectURL(url.current);
      url.current = URL.createObjectURL(new Blob([buf], { type: "audio/mpeg" }));
      a.src = url.current;
      await a.play();
    } catch (e) {
      if (mine === turn.current) setError(`${t.clip.split("/").pop()}: ${String(e)}`);
    }
  };
  const ended = useRef(() => {});
  ended.current = () => (queue.current.through || goOn) && void start(queue.current.at + 1);

  useEffect(() => {
    const a = new Audio();
    audio.current = a;
    a.volume = volume;
    const sync = () => setPlaying(!a.paused && !a.ended);
    const end = () => (sync(), ended.current());
    a.addEventListener("play", sync);
    a.addEventListener("pause", sync);
    a.addEventListener("ended", end);
    return () => {
      a.pause();
      a.src = "";
      if (url.current) URL.revokeObjectURL(url.current);
    };
  }, []);
  useEffect(() => {
    if (audio.current) audio.current.volume = volume;
    localStorage.setItem(VOLUME, String(volume));
  }, [volume]);

  return {
    audio,
    now,
    playing,
    error,
    volume,
    setVolume,
    goOn,
    setGoOn,
    clearError: () => setError(""),
    /** Plays `list` from `at`; `through` = to its end. */
    play: (list: Track[], at = 0, through = false) => {
      queue.current = { list, at, through };
      void start(at);
    },
    skip: (by: 1 | -1) => void start(queue.current.at + by),
    toggle: () => {
      const a = audio.current;
      if (!a || !now) return;
      if (a.paused) void a.play().catch(() => {});
      else a.pause();
    },
    stop: () => {
      turn.current++;
      audio.current?.pause();
    },
  };
}
export type Player = ReturnType<typeof usePlayer>;
