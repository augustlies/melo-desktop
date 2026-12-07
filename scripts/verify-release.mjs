// Anonymous public-release acceptance. Never executes the downloaded installer.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const releases = 'https://github.com/augustlies/melo-desktop/releases/'
const endpoint = `${releases}latest/download/latest.json`
const maxInstaller = 256 * 1024 * 1024

export function validateManifest(manifest, version) {
  assert.equal(manifest.version, version, 'latest release must match this checkout')
  const filename = `Melo_${version}_x64-setup.exe`
  const expectedUrl = `${releases}download/v${version}/${filename}`
  const entry = manifest.platforms?.['windows-x86_64']
  const nsis = manifest.platforms?.['windows-x86_64-nsis']
  assert.equal(entry?.url, expectedUrl, 'installer must belong to the matching immutable tag')
  assert.equal(typeof entry.signature, 'string')
  assert.ok(entry.signature.length > 0 && entry.signature.length <= 16 * 1024)
  assert.deepEqual(nsis, entry, 'both updater platform aliases must agree')
  return { ...entry, filename }
}

async function download(url, limit) {
  const signal = AbortSignal.timeout(300_000)
  // Check every redirect ourselves so HTTPS can never be downgraded.
  for (let n = 0; n <= 5; n++) {
    const parsed = new URL(url)
    assert.ok(parsed.protocol === 'https:' && !parsed.username && !parsed.password)
    const response = await fetch(parsed, { redirect: 'manual', signal })
    if ([301, 302, 303, 307, 308].includes(response.status)) {
      await response.body?.cancel()
      assert.ok(response.headers.get('location'), 'redirect must have a location')
      url = new URL(response.headers.get('location'), parsed).href
      continue
    }
    assert.ok(response.ok, `anonymous download returned HTTP ${response.status}`)
    const chunks = []
    let size = 0
    for await (const chunk of response.body) {
      size += chunk.length
      assert.ok(size <= limit, 'release response exceeded its byte bound')
      chunks.push(chunk)
    }
    return Buffer.concat(chunks)
  }
  throw new Error('too many release redirects')
}

async function main() {
  assert.ok(process.argv.slice(2).every(arg => arg === '--release'))
  const config = JSON.parse(await readFile(join(root, 'src-tauri/tauri.conf.json'), 'utf8'))
  assert.deepEqual(config.plugins.updater.endpoints, [endpoint])
  assert.equal(config.plugins.updater.requireSignedVersion, true)
  const directory = await mkdtemp(join(tmpdir(), 'melo-public-release-'))
  try {
    console.log(`Checking public release ${config.version} without GitHub credentials`)
    const manifestBytes = await download(endpoint, 1024 * 1024)
    const entry = validateManifest(JSON.parse(manifestBytes), config.version)
    const bytes = await download(entry.url, maxInstaller)
    assert.ok(bytes.length > 1024 * 1024 && bytes.subarray(0, 2).toString() === 'MZ')
    const signature = await download(`${entry.url}.sig`, 16 * 1024)
    assert.equal(signature.toString().trim(), entry.signature.trim())
    const manifestPath = join(directory, 'latest.json')
    const installerPath = join(directory, entry.filename)
    await writeFile(manifestPath, manifestBytes)
    await writeFile(installerPath, bytes)
    const args = ['test', '--manifest-path', 'src-tauri/Cargo.toml', '--lib']
    if (process.argv.includes('--release')) args.push('--release')
    args.push('updates::tests::verify_downloaded_release_without_installing', '--', '--ignored', '--exact', '--nocapture')
    const result = spawnSync('cargo', args, {
      cwd: root,
      stdio: 'inherit',
      timeout: 15 * 60_000,
      env: {
        ...process.env,
        MELO_UPDATE_MANIFEST: manifestPath,
        MELO_UPDATE_INSTALLER: installerPath,
        MELO_UPDATE_FROM_VERSION: '0.1.1',
        MELO_UPDATE_ENDPOINT: endpoint,
      },
    })
    if (result.error) throw result.error
    assert.equal(result.status, 0, 'production updater discovery/signature validation failed')
    console.log(JSON.stringify({
      version: config.version,
      installerBytes: bytes.length,
      sha256: createHash('sha256').update(bytes).digest('hex'),
      anonymous: true,
      installed: false,
    }))
  } finally {
    await rm(directory, { recursive: true, force: true })
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch(error => {
    console.error(error.message)
    process.exitCode = 1
  })
}
