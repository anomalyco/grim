#!/usr/bin/env bash
# Builds Grim for iPadOS (iOS): the Rust static library (crates/app's `grim_ios_create_view`,
# with Rune's iOS `RuneView` Swift package) as `RuneView.xcframework`, then the Swift host app
# `Grim.app` in ios/App.
#
#   native/ios/build.sh [sim|device|all] [--release] [--run | --install] [--simulator UDID | --device-id UDID] [--regen]
#
#   sim       (default) aarch64-apple-ios-sim slice + Grim.app for the iOS Simulator.
#   device    aarch64-apple-ios slice + Grim.app for devices.
#   all       both slices in one RuneView.xcframework, then both apps.
#   --release build cargo and Xcode in Release (debug otherwise). Use it for a device.
#   --run     after a simulator build, install and launch Grim on a booted iPad Simulator
#             (the first booted one, or --simulator UDID).
#   --install after a device build, sign Grim.app with the Apple Development team (automatic
#             signing, allowProvisioningUpdates), install it on the paired iPad over the local
#             network (devicectl) and launch it (the first paired iPad, or --device-id UDID).
#             Unlock the iPad first; the first launch may ask to trust the developer certificate.
#   --regen   regenerate App/Grim.xcodeproj from App/project.yml with xcodegen.
#
# Rune is the upstream `dev` git dependency in crates/app/Cargo.toml (Cargo fetches it, pinned by
# Cargo.lock). build.sh finds that checkout through `cargo metadata`; set RUNE_DIR to override.
# Needs Xcode with an iOS SDK, the Rust targets aarch64-apple-ios-sim
# (and aarch64-apple-ios for device/all): `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`.
# The generated ios/RuneView/ (Rune's Swift package + our xcframework) and ios/build/ are not
# committed.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
native="$(cd "$here/.." && pwd)"
bundle_id=co.anoma.grimoire.ios

mode=sim
release=0
run=0
install=0
regen=0
udid="${GRIM_SIM:-}"
device_id="${GRIM_DEVICE:-}"
team_id="${GRIM_TEAM_ID:-R956U7L6NL}"

die() { echo "build.sh: $*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    sim|device|all) mode="$1" ;;
    --release) release=1 ;;
    --run) run=1 ;;
    --install) install=1 ;;
    --regen) regen=1 ;;
    --simulator) [[ $# -ge 2 ]] || die "--simulator needs a UDID"; shift; udid="$1" ;;
    --device-id) [[ $# -ge 2 ]] || die "--device-id needs a UDID"; shift; device_id="$1" ;;
    -h|--help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown argument $1 (try --help)" ;;
  esac
  shift
done

[[ "$(uname)" == Darwin ]] || die "must run on macOS"
if [[ -n "${RUNE_DIR:-}" ]]; then
  rune="$RUNE_DIR"
else
  rune="$(
    cd "$native"
    cargo metadata --format-version 1 2>/dev/null |
      python3 -c '
import json, os, sys

packages = json.load(sys.stdin)["packages"]
manifest = next(p["manifest_path"] for p in packages if p["name"] == "rune")
root = os.path.dirname(manifest)
while root != os.path.dirname(root) and not os.path.isfile(os.path.join(root, "ios", "RuneView", "Package.swift")):
    root = os.path.dirname(root)
print(root)
'
  )" || rune=""
  [[ -n "$rune" ]] || die "couldn't find Rune's checkout from Cargo (set RUNE_DIR)"
fi
[[ -f "$rune/ios/RuneView/Package.swift" ]] || die "Rune's iOS Swift package not found at $rune/ios/RuneView (set RUNE_DIR to a Rune checkout with iOS support)"
command -v xcodebuild >/dev/null || die "xcodebuild not found (install Xcode)"

if command -v rustup >/dev/null 2>&1; then
  export PATH="$(dirname "$(rustup which cargo)"):$PATH"
  [[ -n "${RUSTC:-}" ]] || export RUSTC="$(rustup which rustc)"
fi
command -v cargo >/dev/null || die "cargo not found (install Rust / rustup)"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"
profile=debug
cargo_flags=()
xcode_config=Debug
if ((release)); then
  profile=release
  cargo_flags=(--release)
  xcode_config=Release
fi

slices=()
case "$mode" in
  sim) slices=(sim) ;;
  device) slices=(device) ;;
  all) slices=(sim device) ;;
esac
if ((install)) && [[ " ${slices[*]} " != *" device "* ]]; then
  die "--install needs a device build (device or all)"
fi

# 1. The Rust static library for each slice.
targets=()
for s in "${slices[@]}"; do
  case "$s" in
    sim) targets+=(aarch64-apple-ios-sim) ;;
    device) targets+=(aarch64-apple-ios) ;;
  esac
done
for t in "${targets[@]}"; do
  echo "==> cargo build -p grimoire --lib --target $t ($profile)"
  (cd "$native" && cargo build -p grimoire --lib --target "$t" ${cargo_flags[@]+"${cargo_flags[@]}"})
  [[ -f "$native/target/$t/$profile/libgrimoire.a" ]] || die "missing $native/target/$t/$profile/libgrimoire.a"
done

# 2. Rune's Swift package (copied from the Rune checkout) with our library as RuneView.xcframework.
pkg="$here/RuneView"
echo "==> RuneView package from $rune/ios/RuneView"
mkdir -p "$pkg"
cp "$rune/ios/RuneView/Package.swift" "$pkg/Package.swift"
rsync -a --delete "$rune/ios/RuneView/Sources/" "$pkg/Sources/"
rsync -a --delete "$rune/ios/RuneView/Tests/" "$pkg/Tests/"
rm -rf "$pkg/RuneView.xcframework" "$pkg/.build"
libs=()
for s in "${slices[@]}"; do
  case "$s" in
    sim) t=aarch64-apple-ios-sim ;;
    device) t=aarch64-apple-ios ;;
  esac
  libs+=(-library "$native/target/$t/$profile/libgrimoire.a" -headers "$here/include")
done
echo "==> RuneView.xcframework (${slices[*]})"
xcodebuild -create-xcframework "${libs[@]}" -output "$pkg/RuneView.xcframework" >/dev/null

# 3. The Xcode project (generated from project.yml; committed, so xcodegen is optional).
app_dir="$here/App"
if [[ ! -f "$app_dir/Grim.xcodeproj/project.pbxproj" || $regen == 1 ]]; then
  xcodegen_bin="$(command -v xcodegen || true)"
  [[ -n "$xcodegen_bin" || ! -x /opt/homebrew/bin/xcodegen ]] || xcodegen_bin=/opt/homebrew/bin/xcodegen
  [[ -n "$xcodegen_bin" ]] || die "xcodegen not found (brew install xcodegen) — needed to generate ios/App/Grim.xcodeproj"
  echo "==> xcodegen"
  (cd "$app_dir" && "$xcodegen_bin" generate)
fi

# 4. The host app.
xcodebuild_app() { # <destination> <derived-data-name> <product-sdk> [signed]
  mkdir -p "$here/build"
  local log="$here/build/xcodebuild-$2.log" sign="${4:-0}"
  local flags=(ARCHS=arm64 ONLY_ACTIVE_ARCH=YES)
  if [[ $sign == 1 ]]; then
    flags+=(DEVELOPMENT_TEAM="$team_id" CODE_SIGN_STYLE=Automatic -allowProvisioningUpdates)
  else
    flags+=(CODE_SIGNING_ALLOWED=NO)
  fi
  echo "==> xcodebuild Grim ($1)" >&2
  if ! xcodebuild -project "$app_dir/Grim.xcodeproj" -scheme Grim -configuration "$xcode_config" \
    -destination "$1" -derivedDataPath "$here/build/$2" "${flags[@]}" build >"$log" 2>&1; then
    grep -E "error:|BUILD FAILED" "$log" | head -20 >&2 || tail -30 "$log" >&2
    die "xcodebuild failed ($1); the full log is $log"
  fi
  grep -E "warning: .*(HostController|AppDelegate|SceneDelegate|GrimRune)\.swift" "$log" >&2 || true
  [[ -d "$here/build/$2/Build/Products/$xcode_config-$3/Grim.app" ]] || die "Grim.app was not built ($1); the full log is $log"
}

if [[ " ${slices[*]} " == *" sim "* ]]; then
  xcodebuild_app 'generic/platform=iOS Simulator' sim iphonesimulator
fi
if [[ " ${slices[*]} " == *" device "* ]]; then
  xcodebuild_app 'generic/platform=iOS' device iphoneos "$install"
fi

if ((run)); then
  [[ -d "$here/build/sim/Build/Products/$xcode_config-iphonesimulator/Grim.app" ]] || die "--run needs a simulator build"
  if [[ -z "$udid" ]]; then
    udid="$(xcrun simctl list devices booted | awk -F '[()]' '/iPad/ && /Booted/ {print $2; exit}')"
  fi
  [[ -n "$udid" ]] || die "no booted iPad Simulator; boot one (open -a Simulator) or pass --simulator UDID"
  xcrun simctl terminate "$udid" "$bundle_id" >/dev/null 2>&1 || true
  xcrun simctl install "$udid" "$here/build/sim/Build/Products/$xcode_config-iphonesimulator/Grim.app"
  echo "==> launched on $udid"
  xcrun simctl launch "$udid" "$bundle_id"
fi

if ((install)); then
  app="$here/build/device/Build/Products/$xcode_config-iphoneos/Grim.app"
  [[ -d "$app" ]] || die "--install needs a device build"
  if [[ -z "$device_id" ]]; then
    device_id="$(xcrun devicectl list devices 2>/dev/null | awk '/physical/ && /iPad/ && /(connected|available)/ { for (i = 1; i <= NF; i++) if ($i == "(UDID)") { print $(i - 1); exit } }')"
  fi
  [[ -n "$device_id" ]] || die "no paired iPad found; connect/unlock one or pass --device-id UDID"
  echo "==> installing Grim.app on $device_id" >&2
  xcrun devicectl device install app --device "$device_id" "$app" >&2
  if ! xcrun devicectl device process launch --device "$device_id" --terminate-existing "$bundle_id" >&2; then
    echo "build.sh: installed, but could not launch it — unlock the iPad and open Grim (the first time, trust the developer certificate in Settings > General > VPN & Device Management)" >&2
  fi
fi
