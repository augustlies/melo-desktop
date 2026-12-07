import { test } from 'node:test'
import assert from 'node:assert/strict'
import { validateManifest } from './verify-release.mjs'

function manifest() {
  const entry = {
    url: 'https://github.com/augustlies/melo-desktop/releases/download/v0.1.2/Melo_0.1.2_x64-setup.exe',
    signature: 'synthetic-test-signature',
  }
  return { version: '0.1.2', platforms: { 'windows-x86_64': { ...entry }, 'windows-x86_64-nsis': { ...entry } } }
}

test('published installer must match checkout version, immutable tag and both platform aliases', () => {
  assert.equal(validateManifest(manifest(), '0.1.2').filename, 'Melo_0.1.2_x64-setup.exe')
  assert.throws(() => validateManifest(manifest(), '0.1.3'))
  for (const url of [
    'http://github.com/augustlies/melo-desktop/releases/download/v0.1.2/Melo_0.1.2_x64-setup.exe',
    'https://github.com/augustlies/melo-desktop/releases/download/v0.1.1/Melo_0.1.1_x64-setup.exe',
    'https://example.invalid/Melo_0.1.2_x64-setup.exe',
  ]) {
    const bad = manifest()
    bad.platforms['windows-x86_64'].url = url
    assert.throws(() => validateManifest(bad, '0.1.2'))
  }
  const missing = manifest()
  delete missing.platforms['windows-x86_64-nsis']
  assert.throws(() => validateManifest(missing, '0.1.2'))
  const inconsistent = manifest()
  inconsistent.platforms['windows-x86_64-nsis'].signature = 'other signature'
  assert.throws(() => validateManifest(inconsistent, '0.1.2'))
})
