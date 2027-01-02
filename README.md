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

1. Go to [Releases](https://github.com/DivineToolkit/Deadforge/releases/latest) and download **Deadforge.Setup.exe**.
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
- Pick a hero and hear every voice line, by kind and topic, or search for its words.
- **Pick several** with Ctrl or Shift, then replace, delete, save as MP3 or restore all of them at once. Right-click for everything a line can do.
- **Cut** a line or change its **volume** before it goes in, and hear it first.
- Drop several files on a group to spread them across its lines.
- **My sounds:** a personal sound library with folders, multi-select and drag and drop.

### Recolor (ability effects)
- Pick an ability effect and see it play over the whole page, before and after side by side if you like.
- Change its colors with a color wheel, hex codes or presets, including its child effects.
- **Palette:** pick several colors, and each color of the effect takes one by how hot or cold it is, so multi-color recolors stay clean.
- **Several at once:** tick effects in the list (Shift+click for a run of them), or take the whole hero, and recolor, hide or restore them together. Their main colors show in the list.
- **Only some parts:** tick which parts of an effect change, such as the sparks and not the smoke.
- **Hide in game:** make an effect invisible without deleting the file.

### Effects
- Watch any game effect play by the game's own rules, and see which systems, emitters, operators and renderers it is made of.
- **Parts:** see each layer alone, leave parts out, move control points, and pick the **cast** or **seed** that sets the random values.
- **Edit:** change its settings (lightning bolts and a particle's place in its rope included), add or copy parts and emitters, keep pieces for later, put the effect in an ability, and undo step by step.
- **Grades** say how close the preview is: Exact, Close to the game, Differs from the game, Only a sound, Not started by the game or Does not open here. Where it differs, the page says what and what you can do.
- An effect marked **not named** (the list's filter says **Not named by the game**) is one that nothing in the game's files names. It is most likely left over and may never show up in a match.

### Animations
- See which animation plays when, watch your hero play it right on the page, and choose another one for that moment.

### Physics
- Pick a strand on the model or in the list and tune how a model's hair, skirt, cape or cloth moves, with a live preview that plays the model's own game animations.
- **Joint by joint:** set goal strength, damping, mass, drag, gravity and the rest for each joint, with the names Valve's own cloth editor uses.
- **Add physics** to bones that have none, with presets for hair, skirts, capes, cloth and jiggle.

### Icons and HUD
- Change hero portraits, cards, minimap icons, HUD, shop and item images, one or many at a time. Search by hero, item or file name.
- **Make it fit your way:** show all of the picture, fill the frame, stretch it, or crop, zoom and turn it by hand. A small picture is enlarged and can be sharpened.
- Save pictures as PNG, or only them as a VPK of their own.

### Hero select
- Change a hero's title, name and art on the select screen.
- Draw a title from a font on your computer, or use your own SVG.

### Extractor
- Get game models out as **`.glb`** (mesh, skeleton and textures, opens in Blender) or as the raw game files.
- Browse by **Heroes** (with portraits; some unreleased or variant models show only a letter), Abilities, Weapons, NPCs, Items, Props or World.
- A **live 3D preview** of every model, with its triangle, bone, material and animation counts.
- Tick as many models as you like and extract them in one go.

### Mod Library
- Every mod in your `addons` folder, with your own names, thumbnails, authors and licenses.
- **Add mods** with the button, or drop `.vpk` and `.zip` files anywhere on the window. **Remove** one or several; they go to the recycle bin.
- See which mods change the same files, so you know which one wins.
- Turn mods on and off with one switch. A mod that is off waits in `addons/_disabled`. If its pak number was taken meanwhile, it comes back under the first free one.
- **Put it together** gathers a mod whose files lie in both places.
- **Export** any mod as a `.zip` that works with **Deadlock Mod Manager** (Add Local Mod).

### Saving, testing and sharing
- Every change is held until you press **Save**. **Ctrl+Z** undoes and **Ctrl+Y** redoes edits.
- Deadforge asks before unsaved changes are lost, and offers your saved ones when you open the mod again. When you save over earlier changes you did not restore, **Keep both** sets the earlier ones aside, and you can bring them back under **Backups**. **Replace them** deletes them.
- Undo, **Save**, **Export** and **Test in game** are in the bar at the top of every page.
- **Test in game:** packs your mod into the game's `addons` folder, and starts Deadlock when **start Deadlock after** is ticked.
- **Export:** a VPK wherever you like, or a `.zip` for Deadlock Mod Manager, GameBanana or a friend.
- Packing, exporting, extracting and recoloring run in the background. You see their progress and can cancel them.

### Instant loading
- On the first start, Deadforge offers to prepare the whole game once (about 2.2 GB, or 210 MB for pictures only). After that, pictures and 3D models of game files open right away.
- It runs in the background and only redoes what a game update changed.
- After you update from 0.2.0, the whole preload is made again once. It starts by itself.
- In **Settings** you can pause it, turn it off and keep what is made, or delete it. You can also choose another folder for it: what is made is deleted, not moved, and made again there.

### Look and feel
- A **GMod** theme (Settings) with a full-screen main menu like Garry's Mod, over Deadlock's own hero backgrounds, which are read from your installed game.
- Several themes, compact or comfortable spacing, and smooth animations.
- A **Reduce motion** setting turns off animations and moving effects. Windows' own motion setting stills most animations too.
- Effects, recolor and physics lists are in groups, with search (**Ctrl+F**), arrow keys and stars for the effects you use a lot. Rest the pointer on an effect for a bigger picture, and drag the edge of a list to make it wider. In Physics you can click a part right on the model, and tick several to tune them together.
- Adapts to small windows: the sidebar folds to icons.

## Safety

- Deadforge changes the game's `addons` folder only when you ask it to:
  - **Test in game** and **Pack into addons** write your mod there, and keep backups there of files they replace. Files that are not from Deadforge are always kept. Of your own earlier packs the newest 3 stay for each pak, plus any that saved changes were made on; a pack made since you started Deadforge is replaced without a new copy. **Put back** and deleting those backups work on the same folder.
  - The switches in **Mod Library** move a mod to `addons/_disabled` and back. A mod turned on again may get another pak number, and the number decides which mod wins.
  - **Put it together** moves the files of one mod to the same place.
- Your edits stay in Deadforge until you pack, extract or export them. The exports write where you choose.
- The app loads nothing from the internet. Its only outside links, which open in your browser, are Ko-fi and the two sites in the "Looking for mods?" menu.
- Animation edits keep the game's camera positions as they are, so nothing gives an unfair advantage.
- Deadforge writes a log to `%APPDATA%\Deadforge\logs`, one file a day. Logs are kept for seven days and never sent anywhere.

## Support

Deadforge is free. If it saved you time, you can help pay for my guitar:

<p align="center">
  <a href="https://ko-fi.com/ceerel"><b>ko-fi.com/ceerel</b></a>
</p>

## Build from source

Prerequisites: Rust 1.100.1 (rustup installs it from rust-toolchain.toml), Node 22.13+, pnpm 11, WebView2, and the Visual Studio C++ Build Tools.

The file-format crates (VPK, resources, KeyValues3, game discovery) come from the toolkit repository. Clone it next to this one so that `../DTK/deadlock-toolkit` resolves:

```
<parent>/
  Deadforge/
  DTK/deadlock-toolkit/
```

To build a release, check out the toolkit at the commit it was built with: the line "This copy is Deadforge …" near the top of [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) names it. A newer toolkit need not fit an older Deadforge.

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
