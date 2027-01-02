# Changelog

What changed in Deadforge, for the people who make mods with it.

## Unreleased

### The whole app looks and works anew

- One bar at the top of every page holds undo, Save, Export and Test in game. Lists, search, filters and the panel beside
  them work the same everywhere, and what is needed rarely is behind a button.
- With the full-screen main menu, the bar at the bottom names every page. The greeting at the start is a screen of its
  own in every theme.
- Mods and heroes have names everywhere: a mod is called after what is in it until you name it, never by the id another
  program gave its file, and "Artist brush" is "Violet brush".
- Small windows fold the sidebar to icons. Small text is larger and easier to read in every theme.

### New

- **Voicelines.** Pick several lines and replace, delete, restore or save them together. Cut a line or change its volume.
- **Mod Library.** Add mods with a button or by dropping them anywhere, remove them to the Recycle Bin, and see which mods
  change the same files.
- **Icons & HUD.** Search, pick several, and fit, fill, stretch, crop or enlarge a picture before it goes in.
- **Physics.** Set every joint of a chain by itself, with the settings and names of Valve's cloth editor.
- **Recolor.** Take a whole hero, or the effects you ticked, and recolor, hide or restore them together.
- **Animations.** Your hero plays each animation right on the page.
- **Hero select.** The hero stands there in 3D, as your mod has it. A copied picture goes on the picked part
  with Ctrl+V.

### Fixed

- Opening the Animations page no longer changes the mod.
- A stray `pak01_dir.vpk` in a folder above your mod is no longer taken for the game, and one that was is forgotten.
- Shift with the arrow keys takes one more file, picture, mod or model every time.
- Test in game saves your changes, packs and starts Deadlock with one button.
- A page that needs a mod lists the ones you opened before.
- Physics folds parts of one kind, such as the pieces of a skirt, into one row that picks them all. Joints and
  animations have names people read; the game's own are in the tooltip.
- Recolor names the ability an effect belongs to and finds effects by it, the heroes listed first.
- Ability icons go by the name of their ability.
- Before and after in Recolor always stand on the same floor.
- A menu opens below its button instead of over it, and the same button closes it again. After a menu or a question closes,
  the keyboard is back where it was.
- A mod whose download broke off is no longer added as if it were whole. One that got in before is marked in the Mod
  Library, and adding the whole mod takes its place.
- Dropping a folder, a .rar or a .7z says what to do with it, and a file that is no mod is refused in plain words.
- Voicelines: open groups load again after a search or a change, instead of reading forever.
- Another mod opens at its own hero on Icons & HUD and Animations, and at its own models on Physics.
- The reset of a model's physics is one step to undo, and says so when it fails.
- Two sounds no longer play at once after two quick clicks.
- The voiceline search knows heroes by the names it shows: "holliday" finds what the files call "astro".
- A mod in several files that lost one of them is marked in the Mod Library, and adding it again takes its place.
- A sound dropped on a voiceline goes by its own name in every message.
- The hero on the Animations page no longer covers the list beside it in a small window.
- The folders in the VPK Browser can be walked with the arrow keys.
- After a search the list still shows what you picked, with its group open.
- Tab stays in the window that is open, such as the one that fits a picture, instead of going on to the page behind it.
- The Extractor finds the game again after it was moved to another drive.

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
