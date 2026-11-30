# Build the Schoolwork 3.1 Phase 4A candidate

On Windows x64 with WebView2, Node.js, Rust, and the MSVC toolchain, run these commands from the extracted source folder.

```powershell
npm.cmd ci
npm.cmd run build
cargo test --locked --manifest-path .\core\Cargo.toml
cargo test --locked --manifest-path .\sync-server\Cargo.toml
cargo build --locked --release --features custom-protocol --manifest-path .\src-tauri\Cargo.toml
```

The executable is `src-tauri\target\release\schoolwork.exe` unless you configured another Cargo target directory. The `custom-protocol` feature embeds the locally built interface. The receiver test opens Windows loopback using synthetic data and a test certificate.

Use [the review guide](PHASE4A-REVIEW.md) with a separate data directory. The app reads Schoolwork 3.0 files and upgrades the format on the first successful save. Keep the copy from before the save to compare or roll back.
