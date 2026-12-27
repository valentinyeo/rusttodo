# Windows Edge-Reveal & Docked Panel

## Sub-features
- 6px right-edge strip revealing when cursor enters middle quarter of screen height
- Global hotkeys (`Ctrl+Alt+Space` toggle, `Ctrl+Alt+Shift+Space` dock) with automatic fallbacks
- Windows AppBar docked mode reserving desktop space with draggable left-edge resize
- Live Windows light/dark theme mirroring via `AppsUseLightTheme`
- Live auto-reload when `todo.txt` is edited by `todo-cli` (zero-timer collapsed idle via `WM_MOUSEMOVE` edge trigger, display-off suspend via `GUID_CONSOLE_DISPLAY_STATE`, and 2s coalescable reload when visible/docked; audited for v0.3.1)

## How to get to it (user POV)
Launch `todopanel.exe`, hover the middle of the right screen edge, press `Ctrl+Alt+Space`, or click the system tray icon.

## Driving it with verify.py
Run `todopanel --version`, `todopanel --doctor`, and `todopanel --self-test` on `windows-latest` to prove compilation, startup, layout math, selection clamping, and dock config persistence. Interactive Win32 GDI rendering and AppBar reservation require a live Windows desktop session.

## Gotchas
- Headless CI runners do not have an interactive Explorer desktop for AppBar visual verification; interactive hover/AppBar checks stay documented as live-desktop checks.
