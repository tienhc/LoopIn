import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const windows = process.platform === "win32";
const mac = process.platform === "darwin";
if (!windows && !mac) throw new Error("Native installers support Windows and macOS.");

const args = process.argv.slice(2);
function option(name, fallback) {
  const index = args.indexOf(name);
  if (index === -1) return fallback;
  if (!args[index + 1] || args[index + 1].startsWith("--")) {
    throw new Error(`Missing value for ${name}`);
  }
  return args[index + 1];
}
function run(command, parameters, options = {}) {
  const result = spawnSync(command, parameters, {
    cwd: root,
    stdio: "inherit",
    ...options,
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} failed with status ${result.status}`);
  return result;
}
function capture(command, parameters) {
  const result = run(command, parameters, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  return result.stdout + result.stderr;
}

const extension = windows ? ".exe" : "";
const host = capture("rustc", ["-vV"]).match(/^host: (.+)$/m)?.[1]?.trim();
if (!host) throw new Error("Unable to determine the Rust host target.");
const target = option("--target", host);
if (windows && !target.endsWith("-pc-windows-msvc") || mac && !target.endsWith("-apple-darwin")) {
  throw new Error("The package target must match the operating system.");
}
const version = fs.readFileSync(path.join(root, "Cargo.toml"), "utf8")
  .match(/\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) throw new Error("Unable to determine the native workspace version.");

const buildEnv = { ...process.env };
if (mac) buildEnv.MACOSX_DEPLOYMENT_TARGET ??= "14.2";
// The existing release secrets also work with the standalone packager's
// Minisign signer. Never write private keys to the generated configuration.
if (buildEnv.TAURI_SIGNING_PRIVATE_KEY) {
  buildEnv.CARGO_PACKAGER_SIGN_PRIVATE_KEY ??= buildEnv.TAURI_SIGNING_PRIVATE_KEY;
  buildEnv.CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD ??= buildEnv.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "";
}
for (const key of ["CARGO_PACKAGER_SIGN_PRIVATE_KEY", "APPLE_CERTIFICATE", "APPLE_CERTIFICATE_PASSWORD", "APPLE_SIGNING_IDENTITY", "APPLE_ID", "APPLE_PASSWORD", "APPLE_TEAM_ID"]) {
  if (!buildEnv[key]) delete buildEnv[key];
}
const nativeBinary = path.join(root, "target", ...(target === host ? [] : [target]), "release", `loopin-desktop${extension}`);
const binary = path.resolve(root, option("--binary", nativeBinary));
if (!args.includes("--skip-build")) {
  run("cargo", ["build", "-p", "loopin-desktop", "--release", "--locked", ...(target === host ? [] : ["--target", target])], { env: buildEnv });
}
if (!fs.statSync(binary).isFile()) throw new Error("The native release executable is missing.");

const mediaDir = path.resolve(root, option("--media-dir", path.join(path.dirname(binary), "media-tools")));
const ffmpeg = path.join(mediaDir, `ffmpeg${extension}`);
const whisper = path.join(mediaDir, `whisper-cli${extension}`);
for (const tool of [ffmpeg, whisper]) {
  if (!fs.existsSync(tool)) throw new Error(`Missing native media helper: ${tool}`);
}
const encoders = capture(ffmpeg, ["-hide_banner", "-encoders"]);
if (!encoders.includes("libvpx") || !encoders.includes("libopus")) {
  throw new Error("The FFmpeg helper must support VP8 and Opus encoding.");
}
capture(whisper, ["-h"]);

const output = path.resolve(root, option("--output", path.join("target", "native-installers", target)));
const staging = path.join(output, "staging");
fs.mkdirSync(staging, { recursive: true });
const installedBinary = `loopin${extension}`;
fs.copyFileSync(binary, path.join(staging, installedBinary));
if (mac) fs.chmodSync(path.join(staging, installedBinary), 0o755);

const configFiles = path.join(root, "scripts", "native-packaging");
const icons = path.join(root, "crates", "loopin-desktop", "assets", "app");
const resources = fs.readdirSync(mediaDir, { withFileTypes: true })
  .filter((entry) => entry.isFile())
  .filter((entry) => entry.name === path.basename(ffmpeg) || entry.name === path.basename(whisper)
    || /\.(dll|dylib|txt|md)$/i.test(entry.name) || /^license/i.test(entry.name))
  .map((entry) => ({
    src: path.join(mediaDir, entry.name),
    target: `media-tools/${entry.name}`,
  }));

const config = {
  name: "loopin",
  productName: "LoopIn",
  version,
  identifier: "com.loopin.app",
  publisher: "loopin",
  description: "Desktop meeting assistant",
  category: "Productivity",
  binariesDir: staging,
  binaries: [{ path: installedBinary, main: true }],
  targetTriple: target,
  outDir: output,
  formats: windows ? ["nsis", "wix"] : ["app", "dmg"],
  icons: [path.join(icons, windows ? "icon.ico" : "icon.icns")],
  resources,
};
if (windows) {
  config.nsis = {
    installMode: "currentUser",
    displayLanguageSelector: true,
    languages: ["English", "Vietnamese", "Japanese"],
    customLanguageFiles: { Vietnamese: path.join(configFiles, "Vietnamese.nsh") },
    installerIcon: path.join(icons, "icon.ico"),
  };
  config.wix = {
    template: path.join(configFiles, "wix.wxs"),
  };
  config.windows = {
    allowDowngrades: false,
    ...(process.env.LOOPIN_WINDOWS_CERTIFICATE_THUMBPRINT
      ? { certificateThumbprint: process.env.LOOPIN_WINDOWS_CERTIFICATE_THUMBPRINT, digestAlgorithm: "sha256" }
      : {}),
  };
} else {
  config.macos = {
    minimumSystemVersion: "14.2",
    infoPlistPath: path.join(configFiles, "Info.macos.plist"),
    entitlements: path.join(configFiles, "Entitlements.plist"),
    ...(process.env.APPLE_SIGNING_IDENTITY ? { signingIdentity: process.env.APPLE_SIGNING_IDENTITY } : {}),
  };
  for (const language of ["en", "vi", "ja"]) {
    resources.push({
      src: path.join(configFiles, `${language}.lproj`, "InfoPlist.strings"),
      target: `${language}.lproj/InfoPlist.strings`,
    });
  }
}
const configPath = path.join(output, "packager.json");
fs.writeFileSync(configPath, JSON.stringify(config, null, 2) + "\n");

// Use the pinned packaging CLI without adding a GUI framework or installer
// runtime dependency. npm supplies its CLI path when this script is invoked
// through npm run package:native.
const npmCli = process.env.npm_execpath;
if (!npmCli || !fs.existsSync(npmCli)) {
  throw new Error("Run this script through npm run package:native.");
}
run(process.execPath, [npmCli, "exec", "--yes", "--package=@crabnebula/packager@0.11.2", "--", "packager", "--config", configPath], { env: buildEnv });
if (buildEnv.CARGO_PACKAGER_SIGN_PRIVATE_KEY) {
  const files = fs.readdirSync(output);
  const original = files.find((name) => windows ? name.endsWith("-setup.exe") : name.endsWith(".app.tar.gz"));
  if (!original) throw new Error("Signed updater artifact is missing.");
  const arch = target.startsWith("aarch64") ? "aarch64" : "x86_64";
  const artifact = windows ? original : `LoopIn_${version}_${arch}.app.tar.gz`;
  if (artifact !== original) {
    fs.copyFileSync(path.join(output, original), path.join(output, artifact));
    fs.copyFileSync(path.join(output, `${original}.sig`), path.join(output, `${artifact}.sig`));
  }
  const signature = fs.readFileSync(path.join(output, `${artifact}.sig`), "utf8").trim();
  if (!signature) throw new Error("The updater signature is empty.");
  // Check the signature with the exact public key embedded in LoopIn. Any
  // incompatible private key fails the packaging job before publication.
  run("cargo", ["test", "--workspace", "--locked", "verifies_signed_release_fixture", "--", "--ignored"], {
    env: { ...buildEnv, LOOPIN_UPDATE_TEST_ARTIFACT: path.join(output, artifact) },
  });
  const platform = windows ? `windows-${arch}` : `darwin-${arch}`;
  const entry = {
    version,
    platform,
    artifact: {
      url: `https://github.com/tienhc/LoopIn/releases/download/v${version}/${artifact}`,
      signature,
      format: windows ? "nsis" : "app",
    },
  };
  fs.writeFileSync(path.join(output, "native-update-entry.json"), JSON.stringify(entry, null, 2) + "\n");
}
console.log(`Native packages are in ${output}`);
