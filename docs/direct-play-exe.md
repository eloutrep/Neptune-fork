# Direct game executable

The normal CLI requires `victory.exe run <game> --execute`. For launchers that
accept an executable without arguments, a copy of the same renderer binary
can start the title directly:

1. Build `cargo build --release -p victory`.
2. Copy the executable outside the source tree as `victory.exe`.
3. Put `victory.launch` beside it, containing `GAME=<path to the user's
   game executable>` and optional `VICTORY_NAME=value` runtime defaults.

For example, with the user's own game files outside the source tree:

```text
GAME=D:\MyGame\game_scarlett_master.exe
VICTORY_CACHE_DIR=D:\MyCache
VICTORY_CONSOLE=series-s
```

Launching `victory.exe` without arguments runs the renderer and title
in that process. It does not spawn a command shell or a wrapper child. An
external manager can therefore select the executable that actually renders.
This supplies launch behavior; it adds no upscaling or frame-generation API.

Keep the executable and its matching `.launch` file together. Relative game
paths resolve beside the executable. The working directory becomes that
folder, and the existing `victory-settings.txt`/F10 settings panel continue
to work. As with `Play-Neptune.cmd`, inherited `VICTORY_*` switches are cleared
and the preset is applied first; the settings file fills switches the preset
does not specify. Other environment variables are preserved.

Explicit CLI arguments bypass the sidecar, preserving existing commands and
test tooling. Without a sidecar the ordinary no-argument CLI help remains.
The parser rejects unknown keys, malformed lines and missing/duplicate GAME
paths before changing the environment. No user game path or binaries belong
in the source repository.
