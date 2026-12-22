import fs from "node:fs";
import path from "node:path";

const directory = path.resolve(process.argv[2] ?? "target/native-release-artifacts");
const out = path.resolve(process.argv[3] ?? "target/native-release-manifest");
const fragments = [];
function visit(dir) {
  for (const item of fs.readdirSync(dir, { withFileTypes: true })) {
    const child = path.join(dir, item.name);
    if (item.isDirectory()) visit(child);
    else if (item.name === "native-update-entry.json") fragments.push(JSON.parse(fs.readFileSync(child, "utf8")));
  }
}
visit(directory);
if (fragments.length !== 3) throw new Error("Expected one signed native update from each of the three platforms.");
const version = fragments[0].version;
const platforms = {};
for (const entry of fragments) {
  if (entry.version !== version || platforms[entry.platform] || !entry.artifact?.signature || !entry.artifact?.url) {
    throw new Error("Native update entries are incomplete or disagree on the version.");
  }
  platforms[entry.platform] = entry.artifact;
}
for (const platform of ["windows-x86_64", "darwin-aarch64", "darwin-x86_64"]) {
  if (!platforms[platform]) throw new Error(`Missing native platform ${platform}`);
}
fs.mkdirSync(out, { recursive: true });
const manifest = JSON.stringify({ version, pub_date: new Date().toISOString(), platforms }, null, 2) + "\n";
// Native app reads latest-native.json. The same installer URLs and Minisign
// signatures remain compatible with the existing Tauri updater's latest.json.
for (const filename of ["latest-native.json", "latest.json"]) {
  fs.writeFileSync(path.join(out, filename), manifest);
}
console.log(`Verified manifests assembled for ${version} in ${out}`);
