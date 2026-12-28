# desktop-buddy

![Buddies on top of VS Code in debug mode](.readme/mobs-debug.png)

Each buddy is a folder in `buddies/` with a sprite sheet and a `buddy.json`.

## Build

Requires [Rust](https://rustup.rs) with the MSVC toolchain.

```
cargo run              # debug, with a console to see logs and configuration errors
cargo build --release  # target/release/desktop-buddy.exe
```

The app looks for `config.json` and `buddies/` next to the executable; if there is no `buddies/` there (the case with `cargo run`), it uses the current folder.

### Distribution package

```
powershell -ExecutionPolicy Bypass -File scripts/package.ps1
```

Generates `dist/desktop-buddy-<version>-windows-x64.zip` with the `.exe`, `buddies/`, `config.json`, this README and the licenses. The CRT is statically linked, so you don't need the Visual C++ Redistributable: just extract the zip and open `desktop-buddy.exe`.

`--fps-log` prints the frames per second of each monitor to stderr.

### Measuring performance

```
cargo build --release
pwsh scripts/measure.ps1
pwsh -Command "scripts/measure.ps1 -Exe before.exe,after.exe -Seconds 12 -Runs 3"   # compares versions
```

Runs the app for 30 s with a fixed configuration (one buddy of each type, forever, no mouse) and shows CPU, GPU, memory, frames per second, and how much of the cost comes from each part. Open windows and other programs affect the results: to compare versions, pass both `.exe` files, which run alternately. The mode used, `--bench`, can also be launched by hand.

## Structure

The project has two parts: `crates/buddy-core`, the engine (behaviors, windows, drawing, tray), and `desktop-buddy`, at the root, which is just `src/main.rs` and the content. To use the engine in another app, see [buddy-core in another app](#buddy-core-in-another-app).

```text
src/main.rs          the app: name, icon and where the buddies come from
crates/buddy-core/   the engine
config.json
buddies/
  blob/
    buddy.json
    sheet.png
  nina/
  pino/
  tito/
```

The buddies that ship with the app:

| Folder | Who they are | Where they walk | Personality |
|---|---|---|---|
| `blob` | green blob | floor | calm |
| `pino` | little robot | floor | hurried, hardly ever sleeps (and recharges its battery when it sleeps) |
| `nina` | little bat | ceiling, upside down | short strolls, sleeps wrapped in its wings |
| `tito` | snail | right wall | very slow and very sleepy |

### `config.json` (optional)

Everything here can also be changed in the [settings window](#settings), without editing the file.

| Field | Default | Description |
|---|---|---|
| `min_buddies` | 1 | minimum number of buddies on screen |
| `max_buddies` | 3 | maximum number |
| `lifetime` | `{ "min": 60, "max": 180 }` | how long (s) each buddy stays on screen; `null` = forever |
| `respawn_delay` | `{ "min": 3, "max": 15 }` | wait (s) between a buddy leaving and the next one appearing |
| `interactive` | `true` | allows grabbing, dragging and throwing the buddies with the mouse |
| `max_fps` | 30 | frame rate limit; `null` = the monitor's refresh rate |
| `hide_on_fullscreen` | `true` | hides the buddies on the monitor that has a game, video or presentation in full screen |
| `behaviors` | all `true` | `{ "cursor", "petting", "climb", "social" }`: turns each behavior on and off (see below) |
| `extras` | all `true`, except `sounds`, `names` and `attack` | `{ "balloons", "ball", "bedtime", "rare", "costumes", "mood", "friends", "system", "sounds", "names", "talk", "attack" }`: turns each extra on and off (see below) |
| `volume` | 0.5 | sound volume, from 0 to 1 |
| `music` | `{ "on": true, "volume": 0.3 }` | the music of the [maps](#mapsjson-optional), with its own volume |
| `language` | `"auto"` | `"pt-BR"`, `"en"` or `"auto"`: Portuguese if Windows is in Portuguese, otherwise English |
| `dpi_scaling` | `true` | follows the Windows scale of each monitor: size, speed, `padding` and physics grow together |

```json
{
  "min_buddies": 2,
  "max_buddies": 4,
  "lifetime": { "min": 60, "max": 180 },
  "respawn_delay": { "min": 3, "max": 15 },
  "interactive": true
}
```

On startup, the app draws a number between `min_buddies` and `max_buddies`, and for each one draws the type (folder) and the monitor.

**Monitors:** changes in resolution, a monitor being turned on or off, and the taskbar being moved or resized are detected in about 1 second, without restarting the app. The buddies stay on the same monitor (or move to the closest one, if theirs is gone); whoever is in your hand is dropped.

**Scale (DPI):** on a monitor at 150% the buddy appears bigger than on one at 100%, and changes size when dragged from one to another or when the scale changes. With an integer `scale`, the size is rounded to an integer multiple of the drawing, so the pixel art stays sharp (`scale: 3` at 150% becomes 5x, not 4.5x). `speed`, `padding` and `scale` in `buddy.json` apply at 100%.

**Rotation:** each buddy fades in, lives for a random time from `lifetime`, and fades out. Its spot stays empty for a random time from `respawn_delay`, and then another one appears (type and monitor drawn again). Every time one leaves, the desired number is drawn again, so the population varies between `min_buddies` and `max_buddies` over time. The lifetime only counts down while the buddy is on the ground: it never disappears in your hand or in the middle of a throw.

**Interaction:** click and hold on top of a buddy to pick it up (only the drawing counts, or its `hitbox`, if it has one; other clicks go to the window below); drag it (it can switch monitors) and let go to throw it. It spins in the air, bounces off the screen edges, and bounces at most twice before landing on its own edge (ceiling, walls or floor, depending on its anchor). It can be turned on/off with `interactive` or in the settings (*Grab and throw*).

> When you pick up a buddy, the Desktop Buddy window gets focus; the window you were in (e.g. a game) loses focus until you click on it again.

### `maps.json` (optional)

Next to `config.json`. Each map is a group of buddies with its own pace; with one selected (*Buddies* tab), only its buddies appear:

```json
[
  {
    "name": "Garden",
    "music": "garden.mp3",
    "max": 6,
    "lifetime": { "min": 60, "max": 180 },
    "respawn": { "min": 5, "max": 15 },
    "mobs": [
      { "mob": "Blob", "weight": 5, "max": 4 },
      { "mob": "Nina", "max": 1, "respawn": { "min": 600, "max": 1200 } }
    ]
  }
]
```

| Field | Required | Description |
|---|---|---|
| `name` | yes | map name, must be unique |
| `name_en` | no | the name in English |
| `music` | no | an MP3 from the `music/` folder, next to `maps.json`, played on repeat |
| `max` | yes | how many alive in total; if the window's maximum is lower, the window's value applies |
| `lifetime` | no | how long (s) each one stays; without it, forever |
| `respawn` | yes | how long (s) until it respawns, counted from when it left |
| `mobs[].mob` | yes | the buddy's `name` (uppercase/lowercase and accents don't matter) |
| `mobs[].weight` | no | the chance in the draw, relative to the others on the map (default 1) |
| `mobs[].max` | no | how many of this one alive at the same time (default: the map's `max`) |
| `mobs[].lifetime` / `mobs[].respawn` | no | replace the map's values |
| `mobs[].first` | no | how long (s), from when the map opens, until it can appear for the first time; without it, it can show up right away |

Whoever is at the limit, or waiting to respawn, is left out of the draw. Whoever you call from the window always comes, even at the limit or from outside the map. When switching maps, those who don't belong to the new one fade out and its own buddies appear. A map with an error is left out, with a warning; if the problem is only the music, the map runs without it.

The music changes with the map, plays under the sounds, and goes quiet when the buddies are paused or hidden.

### Settings

Left-click the tray icon. The window opens near it; drag it by the top to move it, and close it with the X or Esc (the app keeps running). Changes apply immediately.

| Tab | What's in it |
|---|---|
| *Home* | pause, hide, throw the ball, how many stay on screen (minimum and maximum; with a map, only the maximum), sounds, and calling a buddy (up to 20, or `max_buddies` if it's higher) |
| *Buddies* | [create or edit a buddy](#create-and-edit-buddies), [install a `.zip`](#packages), how long each one stays and the wait until the next; with a [`maps.json`](#mapsjson-optional), the map |
| *Behavior* | each behavior and each extra (see below), and grab and throw with the mouse |
| *System* | volume (with map music, *Buddy sounds* and *Background music*, each with its own volume and mute), frames per second, full screen, monitor scale, clickable area, and language |

- **Pause** freezes the buddies where they are; you can't grab them, the lifetime doesn't count down, and the app barely uses any CPU. **Hide** removes everyone from the screen. In both cases you can't call anyone.
- **Show clickable area** paints over each buddy the silhouette of its drawing (cyan) and its `hitbox`, if it has one (yellow; that's the one that counts for clicks).
- **Open folder** shows, in Explorer, the folder with `config.json` and `buddies/`.
- **Reload** rereads `config.json` and `buddies/` without restarting and draws the buddies again, keeping what you chose in the window. A buddy folder with an error is left out, with a warning; if the problem is in `config.json` or no buddies are left, everything stays as it was.
- **Restore defaults** does the same and forgets what you chose: the `config.json` applies again.

The right-click on the icon shows only *Quit*, which is also in the footer of the window.

Whoever you call is one extra, even above the maximum: when they leave, the count goes back into range. Changing the minimum or maximum removes the surplus right away.

What you choose is stored in `%APPDATA%\desktop-buddy\state.json` and applies the next time the app opens (with at least one buddy, even if you removed them all). `config.json` is never changed; if you change any value in it, your edit applies and the old choices are forgotten.

### Create and edit buddies

Under *Buddies > Create or edit* (or by opening the app with `--editor`). Drag a PNG into the window, or choose one of your buddies to change. The PNG is a sprite sheet: one animation per row, with frames of the same size side by side, with no space between them.

1. **Frames**: the editor guesses the frame size and the animations (rows in the order standing, walking, in the air, in hand and sleeping; with a single row, it's the walk). To fix it, choose the animation and drag over its frames. Only *Walking* is required: the others can be turned off, and the editor tells you what appears in their place.
2. **Clickable area**: the drawing itself, or a pill that you can drag and stretch with the mouse.
3. **Manner**: which edge it walks on, size, speed, sleep, reaction to the cursor, windows, and where the head is (hats and balloons), with a preview of it walking.

*Save* writes to `buddies/<name>/` and the buddy appears on screen. A new buddy never deletes another: with a repeated name, the folder becomes `name-2`. When editing, `buddy.json` is rewritten and its own sounds are kept (they are still chosen only through [`buddy.json`](#buddiesnamebuddyjson)).

### Packages

To share a buddy, open it in the editor and use *Export .zip*. To install, drag the `.zip` into the settings window or the editor's window, or use *Buddies > Install a .zip*. If you already have a buddy with the same name, the app asks whether to replace it (the old one goes to the Recycle Bin) or keep both.

A package can contain several buddies (up to 50), each in a folder with its own `buddy.json`, or just one, at the root. From the `.zip`, only the `buddy.json`, the image and the WAVs it references are used, after being checked; everything else is ignored. If one of the buddies has an error, nothing is installed and the reason appears in the window.

### Behaviors

- **Mouse** (`cursor`): with the cursor nearby, each one reacts in its own way: Blob is curious and goes over to it, Nina is skittish and runs away if the cursor arrives fast (slowly, you can catch her), Pino and Tito just turn to look.
- **Petting** (`petting`): move the mouse over a buddy (without clicking) and it hops with a heart.
- **Windows** (`climb`): those that walk on the floor (`anchor: bottom`) sometimes jump onto a window, walk along it and come back down. They also land on windows when thrown. If the window is dragged, they go along with it; if it closes, is minimized, covered, or jumps away (e.g. snapped into a corner of the screen), they fall. Maximized windows, system windows, tool windows and overlays don't count.
- **Encounters** (`social`): two buddies that cross paths on the same edge (or window) sometimes stop, greet each other and go back the way they came.

To turn off, for example, only the windows: `"behaviors": { "climb": false }`. When the buddies are paused or hidden, none of this runs (not even reading the windows).

### Extras

All are on by default, except sounds, names and attack. Each one can be turned off in the settings or in `config.json`, for example `"extras": { "ball": false }`.

- **Balloons** (`balloons`): "zzz" when sleeping, "!" when startled (grabbed with the mouse, running from the cursor, or when the window under them disappears) and "?" when the cursor comes close.
- **Ball** (`ball`): they chase, kick and, after a while, get tired and rest. With *Grab with the mouse* on, you can also pick it up and throw it. It falls to the floor or, if nobody is on it, to the edge of whoever is on screen. To put it away, turn off *Ball* in the settings.
- **Bedtime** (`bedtime`): from 22:00 to 6:00 they sleep more often and for longer; from 6:00 to 11:00 they hardly sleep and stop less.
- **Rare buddy** (`rare`): 1 in every 100 is born golden.
- **Seasonal outfits** (`costumes`): straw hat in June, pumpkin in October and Santa hat in December.
- **Mood** (`mood`): each one reacts to what happens to it, and the effect wears off over time.
  - *Happy*, after petting: moves faster, stops less, hops, and trusts the mouse (Nina stops running away, and those who were only looking come closer).
  - *Sulking*, after about three throws in a row: gets a little cloud over its head, moves slowly, turns its back on the cursor, doesn't greet anyone and doesn't want anything to do with the ball. It wears off in about 1 minute, faster if it sleeps; two pettings are usually enough to make up. Putting it down gently doesn't annoy it.
  - *Tired*, after being awake for a long time: moves more slowly, stops more and falls asleep more easily. If it's woken up early, it stays sleepy.
- **Friendships** (`friends`): types that greet each other more than three times become friends (until the app closes), and their encounters usually end in a stroll side by side, a race or a game of hide-and-seek: one disappears, the other goes looking. With the ball on screen, nobody plays anything else.
- **React to the computer** (`system`): battery at 20% or less, unplugged, makes everyone sleepy; processor usage above 85% for a few seconds makes them sweat; and they disappear while Windows' Focus Assist (Do Not Disturb) is on (the tray icon's tooltip says so).
- **Sounds** (`sounds`): short, one at a time, when grabbed, thrown, landing, petted, greeting, startled, and kicked. The volume can also be adjusted in the settings.
- **Name on hover** (`names`): shows the name of whoever is under the cursor.
- **Small talk** (`talk`): every 2 to 5 minutes, one of them stops and says a random phrase. The phrases are in `falas.txt`, next to `config.json`, one per line (up to 300 characters), and the English ones in `falas.en.txt`. Without the file for the current language, nobody talks and the option doesn't appear.
- **Click to attack** (`attack`): each click takes a bit of their health instead of grabbing; on the third one in a row, they die. Whoever stops being hit recovers. It only works for buddies that have the `die` animation; the others keep being grabbed.

To see a hat or bedtime out of season, launch the app with `--now=month-dayThour`, such as `--now=10-31T23`.

### `buddies/<name>/buddy.json`

The [editor](#create-and-edit-buddies) writes this file; here is what each field does.

```json
{
  "name": "Blob",
  "sheet": "sheet.png",
  "anchor": "bottom",
  "padding": 0,
  "speed": 80,
  "steps": { "min": 2, "max": 6 },
  "scale": 3,
  "sleep": { "chance": 0.08, "min": 15, "max": 40 },
  "frames": {
    "width": 32,
    "height": 32,
    "facing": "right",
    "idle": { "row": 0, "count": 4, "fps": 4 },
    "walk": { "row": 1, "count": 6, "fps": 10 },
    "fall": { "row": 2, "count": 4, "fps": 10 },
    "drag": { "row": 3, "count": 4, "fps": 6 },
    "sleep": { "row": 4, "count": 4, "fps": 2 }
  }
}
```

| Field | Required | Description |
|---|---|---|
| `name` | yes | buddy name |
| `sheet` | no | PNG image, relative to the folder; without it, uses the only `.png` in the folder |
| `anchor` | no | edge it walks on: `bottom` (default), `top`, `left` or `right`; its feet face that edge |
| `padding` | no | distance in pixels from the edge of the usable area, which already excludes the taskbar (default 0) |
| `speed` | yes | walking speed, in pixels per second |
| `steps.min` / `steps.max` | yes | how many steps it takes before stopping; **1 step = 1 cycle of the `walk` animation** |
| `scale` | no | multiplies the sprite size (default 1); useful for small pixel art |
| `sleep` | no | `{ "chance", "min", "max" }`: chance (0 to 1) of falling asleep at the end of each walk and how long it sleeps, in seconds (default `0.08`, `15` and `40`; `chance: 0` = never sleeps); `"zzz": false` removes the "zzz" balloon, for those who already have a "Z" in the drawing |
| `feet` | no | `{ "x", "y" }`: the point of the frame that touches the edge, and around which it turns sideways (default: the middle of the frame's base); see below |
| `head` | no | `{ "x", "y" }`: the top of the head, for balloons, hearts and hats (default: the middle of the frame, at the height of the drawing); see below |
| `hitbox` | no | `{ "x", "y", "width", "height" }`: pill-shaped clickable area, in pixels of the frame; without it, the drawing is used (see below) |
| `cursor` | no | `{ "reaction", "radius", "attack" }`: `reaction` is `look` (default), `approach`, `flee` or `ignore`; `radius` is the distance in pixels at which it notices the cursor (default 160); `attack` is the chance (0 to 1) of playing `acts.attack` when the cursor comes close, once per visit (default 0) |
| `climb` | no | `{ "chance", "jump" }`: chance (0 to 1) of jumping onto a window at the end of each pause (default `0.12`; 0 = never jumps) and maximum jump height (default 600) |
| `social` | no | `false` = doesn't greet the others (default `true`) |
| `frames.width` / `frames.height` | yes | size of each frame in the sheet |
| `frames.facing` | no | which way the drawing faces: `right` (default) or `left`; the other side is mirrored |
| `frames.walk` | yes, or `idle` | walking animation; with only `idle`, the buddy never leaves its spot (a plant, for example) |
| `frames.idle` | no | standing animation; without it, uses the first frame of `walk` |
| `frames.fall` | no | in-the-air animation, after being thrown; without it, uses `walk` |
| `frames.drag` | no | animation while held by the mouse; without it, uses `walk` |
| `frames.sleep` | no | sleeping animation (never mirrored); without it, uses `idle` very slowly (or the first frame of `walk`) |
| `acts` | no | animations with their own image: `die`, `attack` and `action` (see below) |
| `catch` | no | chance (0 to 1) of being caught in story mode (default 0.5) |
| `info` | no | what the story mode collection shows about it: `[["Race", "Plant"], ["Level", "1"]]` |
| `en` | no | `{ "name", "info" }` in English; whatever is missing stays in Portuguese |

Each animation is `{ "row": row, "start": starting column (default 0), "count": frames, "fps": frames per second }`, counting from 0 at the top-left corner of the sheet. It also accepts its own `feet` and `head`, instead of the buddy's, for poses where they move. With `"once": true`, it plays once and stays on the last frame instead of repeating (for `drag`, for example).

On the ground, the buddy alternates between walking (from `steps.min` to `steps.max` steps, in a random direction, turning at the corners) and standing still for 1 to 4 seconds. Sometimes, instead of just stopping, it falls asleep (see `sleep`); it wakes up on its own, when grabbed or, with interaction on, when the cursor passes over it.

**Clickable area:** for a small, thin or spiky buddy, set a `hitbox`. The coordinates are those of the frame in the sheet, from the top-left corner and before `scale`; the ends of the smaller side are rounded (width equal to height gives a circle). It replaces the drawing in the click test, applies to all animations, and follows rotation, mirroring and spinning. It can extend past the frame's edges, with negative `x` or `y`, for example. Inside it, the click goes to the buddy even where it's transparent. For a 16x16 frame, with 4 pixels of margin around it:

```json
"hitbox": { "x": -4, "y": -4, "width": 24, "height": 24 }
```

To get the values right by eye, turn on *Show clickable area* in the settings (or open the app with `--show-areas`), edit the `buddy.json` and use *Reload*. The editor shows the same while you drag.

**Feet and head:** the coordinates are those of the frame in the sheet, from the top-left corner and before `scale`. In `feet`, `y` equal to `frames.height` is the bottom of the frame, and a smaller value sinks the buddy into the edge. In `head`, without `y` the height is found from the drawing and follows each frame; with `y` it stays fixed during the animation, which is useful for those with something above their head, such as a raised weapon. The editor shows both points and lets you drag them.

```json
"feet": { "x": 16, "y": 30 },
"head": { "x": 14, "y": 8 }
```

**Animations with their own image:** each one in `acts` has its own PNG and frame size, for those that don't fit in the sheet. The frames go from left to right and continue on the row below:

```json
"acts": {
  "die": { "sheet": "die.png", "width": 346, "height": 336, "count": 17, "fps": 10, "feet": { "x": 178, "y": 172 } }
}
```

`die` plays when it leaves or dies from an attack; `attack` and `action` play now and then at the end of a pause, and `attack` also plays when it gets hit. With `cursor.attack` above 0, `attack` stops playing at random: only when the cursor is nearby or when it's hit. `feet` is the point of the frame that stays on the buddy's feet (default: the middle of the base). The editor keeps these animations, but doesn't edit them.

**Custom sounds:** `sounds` replaces this buddy's sounds with WAVs from its folder (8- or 16-bit PCM); `null` means no sound. The names are `grab`, `throw`, `land`, `pet`, `greet`, `scare` and `kick`:

```json
"sounds": { "pet": "hi.wav", "land": null }
```

An animation can also have a sound: its name is the animation's (`walk`, `idle`, `fall`, `drag`, `sleep`, `die`, `attack` or `action`), and it plays whenever the animation reaches the frame `sound_frame` (default 0, the first one). It only plays if no other sound is playing, and other sounds interrupt it:

```json
"sounds": { "walk": "step.wav" },
"frames": { "walk": { "row": 0, "count": 10, "fps": 20, "sound_frame": 7 } }
```

Folders with errors (invalid JSON, unknown field, animation larger than the image...) are ignored, and the reason appears in a warning on startup (in `cargo run`, in the console). Only one instance of the app runs at a time.

## buddy-core in another app

The app says who it is and provides the buddies; the rest comes from the engine. They can come from a folder that the user edits (`Content::Folder`, as here) or be embedded inside the `.exe`:

```toml
[dependencies]
buddy-core = { path = "../desktop-buddy/crates/buddy-core" } # or { git = "..." }
```

```rust
use buddy_core::{AppInfo, Content, EmbeddedBuddy, Icon, IconArt, Sayings, Sound, SoundClip, Theme};

static BUDDIES: &[EmbeddedBuddy] = &[EmbeddedBuddy {
    json: include_str!("../buddies/poring/buddy.json"),
    sheet: include_bytes!("../buddies/poring/sheet.png"),
    sounds: &[SoundClip { sound: Sound::Land, wav: include_bytes!("../buddies/poring/land.wav") }],
    images: &[], // the PNGs for `acts`: ("die.png", include_bytes!(...))
}];

static ICONS: &[IconArt] = &[
    IconArt::new(Icon::Ball, include_bytes!("../icons/ball.png"), 2.0),
    IconArt::new(Icon::Heart, include_bytes!("../icons/heart.png"), 2.0).animated(8, 10.0), // 8 frames, 10 per second
];

static SOUNDS: &[SoundClip] = &[
    SoundClip { sound: Sound::Pet, wav: include_bytes!("../sounds/pet.wav") },
    SoundClip { sound: Sound::Kick, wav: &[] }, // no sound
];

fn main() {
    buddy_core::run(AppInfo {
        id: "my-buddy", // unique per app: folder in %APPDATA% and single instance
        name: "My Buddy",
        version: env!("CARGO_PKG_VERSION"),
        icon_resource: 101,
        icons: ICONS, // &[] = all the engine's own
        emotes: &[],  // shown at random, now and then
        sounds: SOUNDS,
        theme: Theme::DEFAULT, // the look of the windows
        story: false,          // story mode
        hide: &[],             // what doesn't appear in the settings
        content: Content::Embedded {
            config: include_str!("../config.json"),
            buddies: BUDDIES,
            maps: "[]",
            music: &[], // the map musics: ("garden.mp3", include_bytes!(...))
            sayings: Sayings::NONE, // or { pt: include_str!(...), en: include_str!(...) }
        },
    });
}
```

- With `Content::Embedded`, the settings don't show *Open folder* or *Reload*, and there is no editor or packages. The format of `buddy.json`, `config.json` and `maps.json` is the same.
- The tray icon comes from the `.exe` resources: copy `build.rs`, `resources.rc` and `assets/icon.ico`.
- `.cargo/config.toml` (static CRT) and `[profile.release]` don't come with the dependency: copy them from here.
- `Content::inspect()` loads everything without opening anything, to test the app's buddies.
- **Small drawings** (`icons`): `Heart`, `Alert` ("!"), `Question` ("?"), `Zzz` (a single "z"), `Storm` (sulking), `Sweat` (sweating), `Ball`, `StrawHat` (June), `Pumpkin` (October) and `SantaHat` (December). Each one is a PNG with no margin, up to 128 pixels per side; `scale` is how many screen pixels one of its pixels is worth (the engine's own use 3). `check_icons` checks all of them in a test.
- **Animated emotes** (`.animated(frames, fps)`): `Heart`, `Alert`, `Question`, `Zzz`, `Storm` and `Sweat` accept up to 64 frames of the same size side by side in the PNG (the 128-pixel limit applies to each frame). `Heart`, `Alert` and `Question` play once and stay on screen at least until the animation ends; `Storm`, `Sweat` and `Zzz` repeat. An animated `Zzz` appears on its own, in place of the three "z"s. The ball and the hats are always static.
- **Random emotes** (`emotes`): made with `IconArt::emote(png, scale)`. Each buddy shows one of them every 45 to 90 seconds. `check_icons` checks these too.
- **Story mode** (`story`): adds the *Collection* tab, where the user turns the mode on. With it on, a double-click tries to catch the buddy: whoever fails runs away, and whoever has already been caught is not affected. The collection shows the silhouette of those who haven't appeared, the name of those who were seen, and the card (`info`) of those who were caught, and only these can be called. Progress is stored in `%APPDATA%\<id>\collection.json`, and *Restore defaults* doesn't delete it.
- **Sounds** (`sounds`): `Grab`, `Throw`, `Land`, `Pet`, `Greet`, `Scare` and `Kick`, and `Walk`, `Idle`, `Fall`, `Drag`, `Sleep`, `Die`, `Attack` and `Action`, from the animations, which are silent in the engine. The buddy's own takes precedence, then the app's, then the engine's. They are 8- or 16-bit PCM WAVs; `check_sounds` checks them in a test. They are off by default: for your app to open with sound, put `"extras": { "sounds": true }` in its configuration.
- **Look** (`theme`): colors, corners, title bar height, font (a file from the Windows fonts folder) and what the app calls its buddies. Change only what you want with `Theme { roundness: 0.5, ..Theme::DEFAULT }`. A `Skin` replaces the title bar, footer, buttons, tabs, X, switches, frames, fields, arrows and sliders with the app's PNGs: each `Piece` says how many pixels of the edges don't stretch. `Cursors` puts the app's cursors (`.ani` files) over the windows and the buddies: arrow, click hand and grab hand, both also in the pressed state; the text and resize cursors remain the Windows ones. `check_theme` checks the images and cursors in a test.
- **Languages**: the engine's windows and messages are in Portuguese and English. The app provides `texts` and `texts_en` in the theme, the `en` of each `buddy.json`, and the phrases in `sayings`. In the engine's code, every user-facing text uses `t!` or `tf!`, with both languages side by side.
- **Sayings** (`sayings`): one phrase per line in each language; `speech`, in the theme, are the colors of the speech frame. In a language without phrases (`""`), nobody talks.
- **Hidden options** (`hide`): `Feature::Ball` and `Feature::Costumes` remove the ball and seasonal outfits from the settings. Turn them off in your app's `config.json` too.

## License

[MIT](LICENSE) © 2026 Guilherme Cruz. The dependencies have their own licenses, all compatible with MIT.
