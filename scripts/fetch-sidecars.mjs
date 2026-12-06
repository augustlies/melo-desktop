import { chmod, mkdir, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

const platform = process.platform;
const arch = process.arch;
if (arch !== "x64" || !["win32", "linux"].includes(platform)) {
  throw new Error(`Sidecars are not configured for ${platform}/${arch}`);
}

const suffix = platform === "win32" ? ".exe" : "";
const denoAsset = platform === "win32"
  ? "deno-x86_64-pc-windows-msvc.zip"
  : "deno-x86_64-unknown-linux-gnu.zip";
const outputDir = join("src-tauri", "sidecars");
const temporary = await mkdtemp(join(tmpdir(), "melo-sidecars-"));

async function latestAsset(repository, name) {
  const response = await fetch(`https://api.github.com/repos/${repository}/releases/latest`, {
    headers: { "Accept": "application/vnd.github+json", "User-Agent": "melo-desktop-build" },
  });
  if (!response.ok) throw new Error(`GitHub API ${repository}: HTTP ${response.status}`);
  const release = await response.json();
  const asset = release.assets.find((candidate) => candidate.name === name);
  if (!asset) throw new Error(`Release ${repository}@${release.tag_name} has no ${name}`);
  return asset.browser_download_url;
}

async function download(url, destination) {
  const response = await fetch(url, { headers: { "User-Agent": "melo-desktop-build" } });
  if (!response.ok) throw new Error(`Download ${url}: HTTP ${response.status}`);
  await writeFile(destination, Buffer.from(await response.arrayBuffer()));
}

function run(command, args) {
  const result = spawnSync(command, args, { stdio: "inherit", shell: false });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} exited with ${result.status}`);
}

try {
  const ytDlpUrl = await latestAsset("yt-dlp/yt-dlp", platform === "win32" ? "yt-dlp.exe" : "yt-dlp_linux");
  const ytDlpTemp = join(temporary, `yt-dlp${suffix}`);
  await download(ytDlpUrl, ytDlpTemp);

  const denoZip = join(temporary, "deno.zip");
  await download(await latestAsset("denoland/deno", denoAsset), denoZip);
  if (platform === "win32") {
    run("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `Expand-Archive -LiteralPath '${denoZip}' -DestinationPath '${temporary}' -Force`]);
  } else {
    run("unzip", ["-oq", denoZip, "-d", temporary]);
  }

  await mkdir(outputDir, { recursive: true });
  const staged = join(temporary, "staged");
  await mkdir(staged);
  await rename(ytDlpTemp, join(staged, `yt-dlp${suffix}`));
  await rename(join(temporary, `deno${suffix}`), join(staged, `deno${suffix}`));
  if (platform === "linux") {
    await chmod(join(staged, "yt-dlp"), 0o755);
    await chmod(join(staged, "deno"), 0o755);
  }
  await rm(outputDir, { recursive: true, force: true });
  await rename(staged, outputDir);
  console.log(`Staged yt-dlp and Deno (${platform}/${arch}) in ${outputDir}`);
} finally {
  await rm(temporary, { recursive: true, force: true });
}
