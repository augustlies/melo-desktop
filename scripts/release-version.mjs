import { readFileSync, appendFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { pathToFileURL } from 'node:url'
export function shouldRelease(current, previous) {
  const parse = value => {
    if (!/^\d+\.\d+\.\d+$/.test(value)) throw new Error('Release version must be major.minor.patch')
    return value.split('.').map(Number)
  }
  const next = parse(current)
  if (current === previous) return false
  const old = parse(previous)
  const first = next.findIndex((n, i) => n !== old[i])
  if (first < 0 || next[first] <= old[first]) throw new Error('Release version must increase')
  return true
}
export function matchingVersions(config, frontend, rust) {
  if (config !== frontend || config !== rust) throw new Error('Tauri, frontend and Rust package versions must match')
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const current = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).version
  const frontend = JSON.parse(readFileSync('package.json', 'utf8')).version
  const rust = readFileSync('src-tauri/Cargo.toml', 'utf8').match(/^version = "([^"]+)"/m)?.[1]
  matchingVersions(current, frontend, rust)
  const tag = `v${current}`
  let publish = true
  if (process.env.GITHUB_EVENT_NAME === 'push' && process.env.GITHUB_REF === 'refs/heads/main') {
    const before = process.env.RELEASE_BEFORE
    if (!before || !/^[0-9a-f]{40}$/.test(before) || /^0+$/.test(before)) throw new Error('Previous main revision is required')
    const previous = JSON.parse(execFileSync('git', ['show', `${before}:src-tauri/tauri.conf.json`], { encoding: 'utf8' })).version
    publish = shouldRelease(current, previous)
  }
  if (process.env.GITHUB_REF?.startsWith('refs/tags/') && process.env.GITHUB_REF !== `refs/tags/${tag}`) throw new Error('Tag must match application version')
  if (publish) {
    let existing
    try { existing = execFileSync('git', ['rev-list', '-n', '1', tag], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim() } catch {}
    const head = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim()
    if (existing && existing !== head) throw new Error('Release tag already belongs to another commit; bump the version')
    if (!existing) {
      execFileSync('git', ['tag', tag, head])
      execFileSync('git', ['push', 'origin', tag], { stdio: 'inherit' })
    }
  }
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `tag=${tag}\npublish=${publish}\n`)
  console.log(`${publish ? 'Release' : 'No version change'}: ${tag}`)
}
