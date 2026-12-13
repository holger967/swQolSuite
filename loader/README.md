# Auto-loader (SUPER EXPERIMENTAL)

Loads swQolSuite automatically every time Stormworks starts, with no injector, background program or Steam launch option.

## Install
1. Build: `cargo build --release` in this folder (output: `target/x86_64-pc-windows-msvc/release/dinput8.dll`).
2. Copy `dinput8.dll` **and** `swqols.dll` into the Stormworks folder (next to `stormworks64.exe`).
3. Start the game normally. The mod loads about 5 seconds after the game window appears.

## Uninstall
Delete `dinput8.dll` from the Stormworks folder.

## How it works
Stormworks loads `dinput8.dll` (DirectInput) by name, so Windows looks in the game folder first.
This `dinput8.dll` passes every DirectInput call on to the real one in the system folder, and loads
`swqols.dll` from its own folder once the game window is up. If `swqols.dll` is missing, or the mod was
already injected, it does nothing else.

## Notes
- Eject and manual injection still work.
- `swqols.dll` is locked while the game runs; close the game before replacing it.
- Antivirus programs may be suspicious of a DLL like this, the same as with the injector.
