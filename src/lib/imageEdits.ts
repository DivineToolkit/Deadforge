// Putting new pictures and colors on the game's images. Used by Icons & HUD and Hero select.
import { open } from "@tauri-apps/plugin-dialog";
import { adjusted, type Adj } from "../components/ColorTool";
import { invokeGroup } from "./edits";
import { editCall } from "./editCall";

export type Replaced = { width: number; height: number; png_width: number; png_height: number; transparent: number };

export async function pickImage(): Promise<string | null> {
  const f = await open({ multiple: false, title: "New image (it is resized to fit)", filters: [{ name: "Image", extensions: ["png", "jpg", "jpeg"] }] });
  return typeof f === "string" ? f : null;
}

/** A dropped or drawn file, put where the backend can read it. */
export async function stage(f: Blob & { name?: string }): Promise<string> {
  const ext = (/\.([a-z0-9]{1,5})$/i.exec(f.name ?? "")?.[1] ?? "png").toLowerCase();
  return editCall<string>("voice_stage_file", await f.arrayBuffer(), { headers: { "x-ext": ext } });
}

/** `keepShape`: a picture without transparency is cut to the old picture's outline. */
export async function replaceImages(paths: string[], file: string, keepShape = true): Promise<Replaced[]> {
  const out: Replaced[] = [];
  await invokeGroup("replace image", async (call) => {
    for (const path of paths) out.push(await call<Replaced>("texture_image", { path, pngPath: file, keepShape }));
  });
  return out;
}

/** `step` hears how many are done. */
export async function recolorImages(paths: string[], adj: Adj, step: (done: number) => void = () => {}) {
  await invokeGroup("recolor images", async (call) => {
    for (const [i, path] of paths.entries()) {
      step(i);
      const c = await adjusted(await call<string>("image_png", { path, original: false }), adj);
      const blob = await new Promise<Blob | null>((res) => c.toBlob(res, "image/png"));
      await call("texture_image", { path, pngPath: await stage(blob!) });
      step(i + 1);
    }
  });
}
