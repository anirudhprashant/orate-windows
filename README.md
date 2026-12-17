# Orate for Windows

Orate is a fast, cross-platform dictation app: hold or tap **Alt+Space**, speak, and polished text lands at your cursor. This repository is the Windows build, forked from [Handy](https://github.com/cjpais/Handy) (MIT).

## What it does

- **Groq Whisper** transcribes your speech (`whisper-large-v3-turbo`, switching to `whisper-large-v3` on long recordings).
- **AI polish** fixes spelling, grammar, and misheard names with Groq `gpt-oss-20b`, falling back to Gemini `gemini-3.1-flash-lite`, then to the raw transcript.
- **Personal glossary**: names and terms in Settings → Advanced → Custom Words are sent to Whisper's prompt and to the polish model. The 42-term default includes Latitude, Riptide, UltraShip, Omarchy, Orate, Vishal, Rumjhum, and more.
- **Instant overlay**: a small pill with a red recording dot appears at the bottom of the screen as soon as you trigger dictation.
- **History** is saved locally (SQLite + recordings).
- **Same settings file** holds both API keys (`post_process_api_keys.groq` and `.gemini`).

## Controls

- `Alt+Space` — toggle recording (hold-to-talk and push-to-talk activation modes are available in Settings).
- `Ctrl+Shift+Space` — dictation with post-processing (enabled by default for this build).
- `Escape` — cancel the current recording.

## Startup

Create a logon task (or use the included setup) with:

```powershell
Orate.exe --start-hidden
```

The main window stays hidden; the tray icon and `Alt+Space` remain active.

## Data locations

- Settings: `%APPDATA%\com.orate.app\settings_store.json`
- History DB: `%APPDATA%\com.orate.app\history.db`
- Logs: `%LOCALAPPDATA%\com.orate.app\logs\handy.log`

## Build from source

Requires Node/Bun, Rust, CMake, Ninja and Visual Studio Build Tools (MSVC):

```powershell
bun install
bun run tauri build --no-bundle
```

The binary is written to `src-tauri\target\release\handy.exe`; copy it to `Orate.exe` beside the `resources` folder.

## Credits

Forked from [Handy](https://github.com/cjpais/Handy) by CJPais (MIT). See `LICENSE` and the upstream [BUILD.md](BUILD.md).
