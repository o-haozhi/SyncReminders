# Build the Schoolwork 3 Phase 3 candidate

The desktop app uses Tauri, Rust, and TypeScript. The Windows build includes the local HTTPS receiver in the desktop process. The source package contains locked dependencies. It includes neither a pairing token nor a certificate signing key.

On Windows x64 with the MSVC C++ toolchain, WebView2, Node.js, and the Rust toolchain, run these commands from the extracted source folder.

```powershell
npm.cmd ci
npm.cmd run build
cargo test --locked --manifest-path .\core\Cargo.toml
cargo test --locked --manifest-path .\sync-server\Cargo.toml
cargo build --locked --release --features custom-protocol --manifest-path .\src-tauri\Cargo.toml
```

The receiver tests use temporary bind addresses on Windows loopback with synthetic reminders. The `custom-protocol` feature bundles the interface into the executable. The executable from the final command is `src-tauri\target\release\schoolwork.exe` unless you set a different Cargo target directory.

Follow [Windows and iPhone review](PHASE3-WINDOWS.md) to rehearse a migration and pair a synthetic list. The v3 app uses the Windows app identifier `app.schoolwork.desktop.v3` and a separate versioned data file. Validate the copied-data rehearsal before moving everyday use to v3.
