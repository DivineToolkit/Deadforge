<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="128" alt="Deadforge logo" />
</p>

<h1 align="center">Deadforge</h1>

<p align="center">
  <b>An all-in-one modding tool for Deadlock.</b><br />
  Browse, preview, recolor, swap, extract and pack Deadlock mods, without touching a command line.
</p>

<p align="center">
  <a href="https://github.com/DivineToolkit/Deadforge/releases/latest"><b>Download</b></a> ·
  <a href="https://ko-fi.com/ceerel"><b>Support on Ko-fi</b></a>
</p>

---

## Download and install

1. Go to [Releases](https://github.com/DivineToolkit/Deadforge/releases/latest) and download **Deadforge Setup.exe**.
2. Run it. It installs for your Windows user and adds Start menu and desktop shortcuts.
3. Windows may show **"Windows protected your PC"** because the installer isn't code-signed. Click **More info**, then **Run anyway**.

Windows 10 or 11, 64-bit. You need Deadlock installed through Steam for the game-file features.

## What it can do

### VPK Browser
- Open any mod's `pakNN_dir.vpk` (or the game's own `pak01_dir.vpk`) and look through every file.
- **List or grid view.** In the grid, models, textures, materials and effects show as pictures.
- **Inline previews:** 3D models with their materials, full-size textures, and sounds you can play.
- **Overview** of what a mod contains: file types by size, biggest folders and files.
- Search every path, filter by file type, and extract any files to a folder.
- **Show game files too**, so you can replace things your mod doesn't include yet.
- Reloads by itself when the VPK changes on disk, for example after a Blender build.

### 3D model viewer
- A lit, textured 3D view of any model, with every animation it has (play, scrub, speed, loop).
- A materials panel with shaders, flags and every texture slot.
- **Replace a model** with one from another VPK or a compiled `.vmdl_c`. Its meshes, materials and textures come along.

### Textures and materials
- **Replace an image** in a material or texture with your own PNG. It's resized and encoded for you.
- Add transparency from a PNG's alpha.

### Voicelines
- Listen to every voice line, filtered by hero, kind, topic, length or text.
- **Replace** lines with your own audio, or **mute** them.
- Drop several files on a group to spread them across its lines.
- **My sounds:** a personal sound library with folders, multi-select and drag and drop.

### Recolor (ability effects)
- Pick a hero and an ability effect, and see it play live with a before and after preview.
- Change its colors with a color wheel, hex codes or presets, including its child effects.
- **Palette:** pick several colors, and each color of the effect takes one by how hot or cold it is, so multi-color recolors stay clean.
- **Several at once:** tick effects in the list (Shift+click for a run of them) and recolor or hide all of them. Their main colors show in the list.
- **Only some parts:** tick which parts of an effect change, such as the sparks and not the smoke.
- **Hide in game:** make an effect invisible without deleting the file.

### Animations
- See which animation plays when, and swap clips between them.

### Physics
- Tune how a model's hair, skirt, cape or cloth moves, with a live preview that plays the model's own game animations.
- **Add physics** to bones that have none, with presets for hair, skirts, capes, cloth and jiggle.

### Icons and HUD
- Change hero portraits, cards, minimap icons, HUD and item images. Your image is resized to fit automatically.

### Extractor
- Get game models out as **`.glb`** (mesh, skeleton and textures, opens in Blender) or as the raw game files.
- Browse by **Heroes** (with portraits), Abilities, Weapons, NPCs, Items, Props or World.
- A **live 3D preview** of every model, with its triangle, bone, material and animation counts, texture thumbnails and animation names.
- Build an extract list and extract everything in one go.

### Mod Library
- Every mod in your `addons` folder, with your own names, thumbnails, authors and licenses.
- Turn mods on and off with one switch.
- **Export** any mod as a `.zip` that works with **Deadlock Mod Manager** (Add Local Mod).

### Saving, testing and sharing
- Every change is held until you press **Save**. **Ctrl+Z** undoes and **Ctrl+Y** redoes edits.
- **Extract to VPK** from any page: save your changes as a mod file wherever you like.
- **Test in game:** packs your mod into the game's `addons` folder and starts Deadlock.
- **Export for Mod Manager:** a `.zip` with your mod's VPK inside, ready for Deadlock Mod Manager, GameBanana or a friend.

### Instant loading
- On the first start, Deadforge offers to prepare the whole game once (about 2.2 GB, or 210 MB for pictures only). After that, pictures and 3D models of game files open right away.
- It runs in the background, can be paused or deleted in **Settings**, and only redoes what a game update changed.

### Look and feel
- A **GMod** theme (Settings) with a full-screen main menu like Garry's Mod, over Deadlock's own hero backgrounds, which are read from your installed game.
- Several themes, compact or comfortable spacing, and smooth animations.
- A **Reduce motion** setting, which Windows' own motion setting also triggers.
- Effects, recolor and physics lists are in groups, with search (**Ctrl+F**), arrow keys and stars for the effects you use a lot. Rest the pointer on an effect for a bigger picture, and drag the edge of a list to make it wider. In Physics you can click a part right on the model, and tick several to tune them together.
- Adapts to small windows: the sidebar folds to icons.

## Safety

- Deadforge only writes into the game's `addons` folder when you press **Test in game**. Everything else stays inside Deadforge until you save or export.
- The app loads nothing from the internet. Its only outside links, which open in your browser, are Ko-fi and the two sites in the "Looking for mods?" menu.
- Animation edits keep the game's camera positions as they are, so nothing gives an unfair advantage.

## Support

Deadforge is free. If it saved you time, you can help pay for my guitar:

<p align="center">
  <a href="https://ko-fi.com/ceerel"><b>ko-fi.com/ceerel</b></a>
</p>

## Build from source

Prerequisites: Rust 1.100.1 (rustup installs it from rust-toolchain.toml), Node 20+, pnpm, WebView2, and the Visual Studio C++ Build Tools.

The file-format crates (VPK, resources, KeyValues3, game discovery) come from the toolkit repository. Clone it next to this one so that `../DTK/deadlock-toolkit` resolves:

```
<parent>/
  Deadforge/
  DTK/deadlock-toolkit/
```

```
pnpm install
pnpm tauri dev      # run in development
pnpm tauri build    # makes the installer in target/release/bundle/nsis
```

Project layout:
- `crates/`: Deadforge's own libraries (textures and models, particles, voice, audio) and `df-golden`, which compares recorded outputs.
- `src-tauri/`: the desktop app's backend.
- `src/`: the user interface (React).

Format references: ValveResourceFormat (MIT). The voiceline index follows vpkmerge (MIT).

## Licence

Deadforge is licensed under the Apache License 2.0 (see [LICENSE](LICENSE)). The libraries and other software it contains stay under their own licences, listed with their texts in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), which the installer ships and **Settings → Licences** shows. It uses LAME (LGPL) for MP3 encoding; that file says how to build Deadforge with a changed version of it.

## Credits

Made by **[CeerelXP](https://github.com/CeerelXP)** (ceerel).

Deadforge isn't affiliated with or endorsed by Valve. Deadlock and its assets belong to Valve Corporation.
