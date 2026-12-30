# Changelog

What changed in Deadforge, for the people who make mods with it.

## 0.3.0

Saved changes made with an older version of Deadforge cannot be opened by this one. Nothing is changed or deleted:
make them again and, when you save, choose **Keep both** to leave the old save on disk. Finish or pack work in progress
before you update.

### New

- **Effects page.** Watch any game effect and see what it is made of. It can stand on a hero, with models, cables,
  lights, floor decals, ropes and trails.
- **Effect editor.** Change an effect step by step with undo. Add parts and emitters, copy them from other effects, put
  one effect in the place of another, keep pieces, and put your effect in an ability. You are warned before a copy that
  will not work.
- **Ability previews.** Give an ability's preview an effect file of its own, Lash's strike preview included.
- **Grades and plain warnings.** Every effect can be graded for how close the preview is, and the page says what
  differs, why nothing shows and what you can do. Effects that nothing in the game's files names are marked.
- **Hero select page.** Change a hero's title, name and art on the select screen.
- **Background jobs.** Packing, exporting, extracting and recoloring show their progress and can be cancelled.
- **Open a zip.** Open the mod inside an exported zip.
- **Licences** are shown in Settings and shipped with the installer.

### Models and previews

- Characters are lit and drawn much more like in game: glass, glows, outlines, rim light, moving textures, normals and
  roughness.
- Heroes can open the way the hero select shows them.
- The viewer says which material features it does not follow.
- A switch for the Deadlock look in character previews.

### Physics

- Custom presets, collision controls and a wind preview.
- The app says why a bone cannot have physics, and tuned physics is saved with the mod.
- Fixes for damaged or unusual models, packed models and lost settings.

### Voice and audio

- Replaced and muted lines keep the right length in game.
- Your audio is encoded the way the game's own voice lines are.
- Fixes for group replace, damaged events files, cancel and lines that no hero says.

### Textures, images and animations

- Replaced textures and see-through patches keep pictures, cut-outs and outlines right.
- Icons & HUD show what belongs to the current mod.
- Animations list every graph a hero plays, with shared clips apart. Camera repairs show as changes you still have to
  save.

### Saving, packing and mods

- Packs contain only what differs from the game.
- Saved changes are offered when you open a mod and are never replaced without asking.
- Much safer handling of the `addons` folder: no file is moved over another, replaced files are backed up, and a
  running game is respected.
- Export a model swap without the mod's own voice and interface images.

### Preload

- After updating, the preload is made again once. It starts by itself.
- Turn it off without deleting what is made.
- Choose another folder for it: what is made is deleted, not moved, and made again there.
- See how fast it goes and how long is left.

### Faster and steadier

- Faster thumbnails, pictures, effects and recoloring.
- A failing page no longer blanks the window.
- Errors are told in plain words, and number fields take what you type, thousands included.
- The app writes a log to `%APPDATA%\Deadforge\logs`, kept for seven days and never sent anywhere.
