import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, existsSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { build, syncVersion } from './build.mjs'

const target = 'aarch64-apple-darwin'
const identity = 'Developer ID Application: Example'
const appleId = { APPLE_ID: 'example@example.com', APPLE_PASSWORD: 'test-only', APPLE_TEAM_ID: 'TESTTEAM' }
const apiKey = { APPLE_API_ISSUER: 'test-issuer', APPLE_API_KEY: 'test-key', APPLE_API_KEY_PATH: 'test.p8' }

function fixture(t) {
  const root = mkdtempSync(path.join(tmpdir(), 'Code Launcher build '))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  mkdirSync(path.join(root, 'src-tauri'))
  writeFileSync(path.join(root, 'package.json'), JSON.stringify({ version: '2.3.4' }))
  writeFileSync(
    path.join(root, 'package-lock.json'),
    JSON.stringify({ version: '1.0.0', packages: { '': { version: '1.0.0' } } }),
  )
  writeFileSync(
    path.join(root, 'src-tauri/Cargo.toml'),
    '[package]\nname = "code-launcher"\nversion = "1.0.0"\n\n[dependencies]\nother = "0.1.0"\n',
  )
  writeFileSync(
    path.join(root, 'src-tauri/Cargo.lock'),
    '[[package]]\nname = "code-launcher"\nversion = "1.0.0"\n\n[[package]]\nname = "other"\nversion = "0.1.0"\n',
  )
  return root
}

test('syncs npm and Cargo without changing dependency versions', (t) => {
  const root = fixture(t)
  assert.equal(syncVersion(root), '2.3.4')
  const lock = JSON.parse(readFileSync(path.join(root, 'package-lock.json')))
  assert.equal(lock.version, '2.3.4')
  assert.equal(lock.packages[''].version, '2.3.4')
  for (const name of ['Cargo.toml', 'Cargo.lock']) {
    const text = readFileSync(path.join(root, 'src-tauri', name), 'utf8')
    assert.match(text, /name = "code-launcher"\nversion = "2.3.4"/)
    assert.equal(text.match(/"0.1.0"/g).length, 1)
  }
})

test('invalid version or missing Cargo lock entry leaves the other manifests alone', (t) => {
  const root = fixture(t)
  const lock = path.join(root, 'package-lock.json')
  const original = readFileSync(lock, 'utf8')
  writeFileSync(path.join(root, 'src-tauri/Cargo.lock'), '')
  assert.throws(() => syncVersion(root), /Cargo.lock/)
  writeFileSync(path.join(root, 'package.json'), '{"version":"1.2"}')
  assert.throws(() => syncVersion(root), /X.Y.Z/)
  assert.equal(readFileSync(lock, 'utf8'), original)
})

test('rejects unsupported hosts and incomplete release credentials before launching tools', () => {
  const run = () => assert.fail('must not run')
  assert.throws(() => build('mac', { hostPlatform: 'linux', run }), /macOS/)
  for (const sourceEnv of [
    {},
    { APPLE_SIGNING_IDENTITY: '-' },
    { APPLE_SIGNING_IDENTITY: identity, APPLE_ID: 'example@example.com' },
  ]) {
    assert.throws(() => build('mac', { hostPlatform: 'darwin', release: true, sourceEnv, run }), /requires/)
  }
})

function simulate(t, { release = false, credentials = appleId, fail } = {}) {
  const root = fixture(t)
  const bundle = path.join(root, 'packaging/.target/mac', target, 'release/bundle')
  const dmg = path.join(bundle, 'dmg')
  const name = 'Code Launcher_2.3.4_aarch64.dmg'
  const output = path.join(root, 'packaging/mac', name)
  mkdirSync(dmg, { recursive: true })
  writeFileSync(path.join(dmg, 'old.dmg'), 'stale')
  mkdirSync(path.dirname(output), { recursive: true })
  writeFileSync(output, 'previous build')
  const calls = []
  const run = (command, args, { cwd, env }) => {
    assert.equal(cwd, root)
    calls.push(command)
    if (command === 'rustc') return { status: 0, stdout: `host: ${target}\n` }
    if (command === 'npm') assert.deepEqual(args, ['ci'])
    if (command === process.execPath) {
      assert.deepEqual(args, [
        path.join(root, 'node_modules/@tauri-apps/cli/tauri.js'),
        'build',
        '--target',
        target,
        '--bundles',
        'app',
        'dmg',
      ])
      assert.equal(env.APPLE_SIGNING_IDENTITY, release ? identity : '-')
      if (!release) assert.equal(env.APPLE_PASSWORD, undefined)
      assert.equal(existsSync(path.join(dmg, 'old.dmg')), false)
      mkdirSync(dmg, { recursive: true })
      writeFileSync(path.join(dmg, name), 'new build')
    }
    if (command === 'codesign') assert.equal(args.at(-1), path.join(bundle, 'macos/Code Launcher.app'))
    if (command === 'hdiutil') assert.deepEqual(args, ['verify', path.join(dmg, name)])
    return command === fail ? { status: 1, stderr: 'simulated failure' } : { status: 0 }
  }
  const start = () =>
    build('mac', {
      root,
      hostPlatform: 'darwin',
      release,
      sourceEnv: { APPLE_SIGNING_IDENTITY: identity, ...credentials },
      run,
    })
  if (fail) assert.throws(start, /simulated failure/)
  else assert.equal(start(), output)
  assert.equal(readFileSync(output, 'utf8'), fail ? 'previous build' : 'new build')
  return calls
}

test('local build exports only the fresh verified DMG in a path containing spaces', (t) => {
  assert.deepEqual(simulate(t), ['rustc', 'npm', process.execPath, 'codesign', 'hdiutil'])
})

for (const credentials of [appleId, apiKey]) {
  test(`release verifies signature, stapling, Gatekeeper and DMG with ${Object.keys(credentials)[0]}`, (t) => {
    assert.deepEqual(simulate(t, { release: true, credentials }).slice(-4), [
      'codesign',
      'xcrun',
      'spctl',
      'hdiutil',
    ])
  })
}

for (const fail of ['npm', process.execPath, 'codesign', 'xcrun', 'spctl', 'hdiutil']) {
  test(`${path.basename(fail)} failure preserves the previous installer`, (t) => {
    simulate(t, { release: true, fail })
  })
}
