# Changelog

What changed in Deadforge, for the people who make mods with it.

## Unreleased

- Physics: **weight** now works. It says how much a part moves the parts it is tied to, and is moved by them; before, the
  game got the number in a place it does not use. A part that is tied only to the body moves the same at any weight.

## 1.0.0 - 2027-01-02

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
- **Hero select page.** Change a hero's title, name and art on the select screen. A title you write has sliders for its
  size and height.
- **A full-screen main menu.** One of the new themes in Settings swaps the sidebar for a menu over Deadlock's own hero
  art, read from your installed game, and a bar along the bottom of every page.
- **Dark purple theme.** Purple on black, with the sidebar as before.
- **Easier lists.** Effects, Recolor and Physics show their lists in groups that open and close, with search (Ctrl+F) and
  arrow keys. Star the effects you use a lot, rest the pointer on one for a bigger picture, and drag the edge of a list
  to make it wider.
- **Several at once.** Tick effects to recolor or hide all of them, or tick physics parts to tune them together.
- **Background jobs.** Packing, exporting, extracting and recoloring show their progress and can be cancelled.
- **Open a zip.** Open the mod inside an exported zip.
- **Licences** are shown in Settings and shipped with the installer.
- The tour shows the Effects page.

### Models and previews

- Characters are lit and drawn much more like in game: glass, glows, outlines, rim light, moving textures, normals and
  roughness.
- Heroes can open the way the hero select shows them.
- The viewer says which material features it does not follow.
- A switch for the Deadlock look in character previews.
- The Effects page says when an effect has ended and offers to repeat it, and names settings in plain words.

### Recolor

- Each effect's main colors show in the list.
- Choose which parts of an effect change, such as the sparks and not the smoke.
- The list says how many effects of your mod it leaves out because they have no colors.

### Physics

- Parts are sorted by what they are, each with a switch of its own. Click a part on the model to pick it; its settings
  are beside the preview.
- Custom presets, collision controls and a wind preview.
- The app says why a bone cannot have physics, and tuned physics is saved with the mod.
- Fixes for damaged or unusual models, packed models and lost settings.

### Voice and audio

- Replaced and muted lines keep the right length in game.
- Your audio is encoded the way the game's own voice lines are.
- Fixes for group replace, damaged events files, cancel and lines that no hero says.
- In a narrow window the player's bar wraps, so the time and the volume stay in view.

### Textures, images and animations

- Replaced textures and see-through patches keep pictures, cut-outs and outlines right.
- Icons & HUD show what belongs to the current mod.
- A see-through interface picture of another shape is padded with clear space instead of stretched, and the app says
  which of the two it did.
- Animations list every graph a hero plays, with shared clips apart. Camera repairs show as changes you still have to
  save.

### Saving, packing and mods

- Packs contain only what differs from the game.
- Saved changes are offered when you open a mod and are never replaced without asking.
- Much safer handling of the `addons` folder: no file is moved over another, replaced files are backed up, and a
  running game is respected.
- Export a model swap without the mod's own voice and interface images.
- Extract to VPK offers to save first, before it asks where the file goes.
- A mod split over two folders is counted whole.

### Preload

- After updating, the preload is made again once. It starts by itself.
- Turn it off without deleting what is made.
- Choose another folder for it: what is made is deleted, not moved, and made again there.
- See how fast it goes and how long is left.

### Faster and steadier

- Faster thumbnails, pictures, effects and recoloring.
- Search finds a hero by the name shown in game, the old name and the code name alike.
- Filters, clip names and buttons stay whole in a small window.
- A failing page no longer blanks the window.
- Errors are told in plain words, and number fields take what you type, thousands included.
- The app writes a log to `%APPDATA%\Deadforge\logs`, kept for seven days and never sent anywhere.
