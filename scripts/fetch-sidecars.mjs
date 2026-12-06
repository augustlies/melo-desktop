import { chmod, copyFile, mkdir, mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

const platform = process.platform;
const arch = process.arch;
if (arch !== "x64" || !["win32", "linux"].includes(platform)) {
  throw new Error(`Sidecars are not configured for ${platform}/${arch}`);
}

const suffix = platform === "win32" ? ".exe" : "";
const target = platform === "win32" ? "x86_64-pc-windows-msvc" : "x86_64-unknown-linux-gnu";
const denoArchive = `deno-${target}.zip`;
const ytDlpVersion = "2026.12.06";
const denoVersion = "2.9.8";
const outputDir = join("src-tauri", "sidecars");
const temporary = await mkdtemp(join(tmpdir(), "melo-sidecars-"));

async function download(url, destination) {
  const curl = platform === "win32" ? "curl.exe" : "curl";
  console.log(`Downloading ${url}`);
  run(curl, [
    "--fail",
    "--location",
    "--retry",
    "3",
    "--retry-all-errors",
    "--connect-timeout",
    "30",
    "--user-agent",
    "melo-desktop-build",
    "--output",
    destination,
    url,
  ]);
  const { size } = await stat(destination);
  if (size === 0) throw new Error(`Download ${url}: empty response`);
}

function powershellLiteral(value) {
  return `'${value.replaceAll("'", "''")}'`;
}

function run(command, args) {
  const result = spawnSync(command, args, { stdio: "inherit", shell: false, timeout: 15 * 60 * 1000 });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} exited with ${result.status}`);
}

try {
  const ytDlpAsset = platform === "win32" ? "yt-dlp.exe" : "yt-dlp_linux";
  const ytDlpUrl = `https://github.com/yt-dlp/yt-dlp/releases/download/${ytDlpVersion}/${ytDlpAsset}`;
  const denoUrl = `https://github.com/denoland/deno/releases/download/v${denoVersion}/${denoArchive}`;
  const ytDlpTemp = join(temporary, `yt-dlp${suffix}`);
  await download(ytDlpUrl, ytDlpTemp);

  const denoZip = join(temporary, "deno.zip");
  await download(denoUrl, denoZip);
  if (platform === "win32") {
    run("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `Expand-Archive -LiteralPath ${powershellLiteral(denoZip)} -DestinationPath ${powershellLiteral(temporary)} -Force`]);
  } else {
    run("unzip", ["-oq", denoZip, "-d", temporary]);
  }

  await mkdir(outputDir, { recursive: true });
  const staged = join(temporary, "staged");
  await mkdir(staged);
  const ytDlpName = `yt-dlp-${target}${suffix}`;
  const denoName = `deno-${target}${suffix}`;
  await copyFile(ytDlpTemp, join(staged, ytDlpName));
  await copyFile(join(temporary, `deno${suffix}`), join(staged, denoName));
  if (platform === "linux") {
    await chmod(join(staged, ytDlpName), 0o755);
    await chmod(join(staged, denoName), 0o755);
  }
  await rm(outputDir, { recursive: true, force: true });
  await mkdir(outputDir, { recursive: true });
  for (const name of [ytDlpName, denoName]) {
    await copyFile(join(staged, name), join(outputDir, name));
  }
  console.log(`Staged yt-dlp ${ytDlpVersion} and Deno ${denoVersion} (${target}) in ${outputDir}`);
} finally {
  await rm(temporary, { recursive: true, force: true });
}
