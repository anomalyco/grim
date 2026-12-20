#!/usr/bin/env bash
# Builds Grim for iPadOS (iOS): the Rust static library (crates/app's `grim_ios_create_view`,
# with Rune's iOS `RuneView` Swift package) as `RuneView.xcframework`, then the Swift host app
# `Grim.app` in ios/App.
#
#   native/ios/build.sh [sim|device|all] [--release] [--run] [--simulator UDID] [--regen]
#
#   sim       (default) aarch64-apple-ios-sim slice + Grim.app for the iOS Simulator.
#   device    aarch64-apple-ios slice + Grim.app for devices (unsigned; sign in Xcode to run on one).
#   all       both slices in one RuneView.xcframework, then both apps.
#   --release build cargo and Xcode in Release (debug otherwise).
#   --run     after a simulator build, install and launch Grim on a booted iPad Simulator
#             (the first booted one, or --simulator UDID).
#   --regen   regenerate App/Grim.xcodeproj from App/project.yml with xcodegen.
#
# Rune is the checkout the desktop app builds against too: worktrees/rune-dev beside native/
# (override with RUNE_DIR). Needs Xcode with an iOS SDK, the Rust targets aarch64-apple-ios-sim
# (and aarch64-apple-ios for device/all): `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`.
# The generated ios/RuneView/ (Rune's Swift package + our xcframework) and ios/build/ are not
# committed.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
native="$(cd "$here/.." && pwd)"
root="$(cd "$native/.." && pwd)"
rune="${RUNE_DIR:-$root/worktrees/rune-dev}"
bundle_id=co.anoma.grimoire.ios

mode=sim
release=0
run=0
regen=0
udid="${GRIM_SIM:-}"

die() { echo "build.sh: $*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    sim|device|all) mode="$1" ;;
    --release) release=1 ;;
    --run) run=1 ;;
    --regen) regen=1 ;;
    --simulator) [[ $# -ge 2 ]] || die "--simulator needs a UDID"; shift; udid="$1" ;;
    -h|--help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown argument $1 (try --help)" ;;
  esac
  shift
done

[[ "$(uname)" == Darwin ]] || die "must run on macOS"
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
xcodebuild_app() { # <destination> <derived-data-name> <product-sdk>
  mkdir -p "$here/build"
  local log="$here/build/xcodebuild-$2.log"
  echo "==> xcodebuild Grim ($1)" >&2
  if ! xcodebuild -project "$app_dir/Grim.xcodeproj" -scheme Grim -configuration "$xcode_config" \
    -destination "$1" -derivedDataPath "$here/build/$2" \
    CODE_SIGNING_ALLOWED=NO ARCHS=arm64 ONLY_ACTIVE_ARCH=YES build >"$log" 2>&1; then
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
  xcodebuild_app 'generic/platform=iOS' device iphoneos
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
