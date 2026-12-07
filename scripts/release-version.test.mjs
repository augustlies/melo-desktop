import { test } from 'node:test'
import assert from 'node:assert/strict'
import { shouldRelease, matchingVersions } from './release-version.mjs'
test('only increasing version changes publish and all three packages agree', () => {
  assert.equal(shouldRelease('0.1.1', '0.1.0'), true)
  assert.equal(shouldRelease('0.1.1', '0.1.1'), false)
  assert.equal(shouldRelease('0.2.0', '0.1.9'), true)
  assert.throws(() => shouldRelease('0.1.0', '0.1.1'))
  assert.throws(() => shouldRelease('next', '0.1.1'))
  matchingVersions('0.1.1', '0.1.1', '0.1.1')
  assert.throws(() => matchingVersions('0.1.1', '0.1.0', '0.1.1'))
})
