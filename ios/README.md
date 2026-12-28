# iOS

Scripts for building and running tasku_peatus on iOS, on the simulator or an iPhone. The
app is a plain Rust binary that `build.sh` puts in an `.app` bundle with
[`Info.plist`](Info.plist) and signs. There is no Xcode project.

iOS support comes from the draft Freya PR
[freya-rs/freya#2380](https://github.com/freya-rs/freya/pull/2380), so `Cargo.toml`
points `freya` and `freya-winit` at that PR's branch until it is merged.

> [!WARNING]
> Location uses the same fixed position in central Tallinn as desktop. There is no
> CoreLocation backend yet.

## Requirements

- macOS with Xcode, selected with
  `sudo xcode-select -s /Applications/Xcode.app/Contents/Developer`.
- `rustup target add aarch64-apple-ios-sim aarch64-apple-ios`
- For the simulator: an iPhone simulator (`xcrun simctl list devices available`).
- For a device: an Apple Developer signing identity, and a provisioning profile for the
  App ID `dev.drigster.taskupeatus` that includes the device. Enable Developer Mode on the
  phone.

## Usage

```sh
ios/build.sh                  # simulator debug build, or --release
ios/deploy.sh --run           # install on the simulator, launch and follow the logs
ios/deploy.sh --remove        # uninstall from the simulator

ios/build.sh --device         # signed build for an iPhone
ios/deploy.sh --device --run  # install on the iPhone, launch and follow the logs
```

`build.sh` writes the bundle to `target/ios/sim/TaskuPeatus.app` or
`target/ios/device/TaskuPeatus.app`, replacing the previous build; extra arguments go to
`cargo`. The bundle version is taken from `Cargo.toml`. With `--run`, logs print in your
terminal (set `RUST_LOG` to change the filter); Ctrl+C stops the app.

## Configuration

All scripts read [`env.sh`](env.sh); override any of these from the environment:

| Variable | Default |
|---|---|
| `IOS_SIMULATOR` | First available iPhone simulator (name or UDID) |
| `IOS_DEVICE` | None; required for `--device` (see `xcrun devicectl list devices`) |
| `IOS_SIGN_IDENTITY` | None; required for `build.sh --device` (see `security find-identity -v -p codesigning`) |
| `IOS_PROVISIONING_PROFILE` | None; path to the `.mobileprovision` file for `build.sh --device` |
| `IPHONEOS_DEPLOYMENT_TARGET` | `17.0`, which must match `MinimumOSVersion` in `Info.plist` |

## Notes

- The window is fullscreen and the layout keeps clear of the status bar and home
  indicator using the window's safe area. It reads the safe area once at startup, so
  `Info.plist` allows only portrait.
- Freya's `IosPlugin` provides the native soft keyboard for text inputs.
- There is no app icon yet; iOS shows a blank one.
