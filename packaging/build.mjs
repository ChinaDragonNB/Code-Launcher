import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const projectRoot = fileURLToPath(new URL('../', import.meta.url))
const product = 'Code Launcher'

// Tauri reads the version from package.json directly. Keep the npm and Cargo files in sync.
export function syncVersion(root) {
  const read = (file) => readFileSync(path.join(root, file), 'utf8')
  const { version } = JSON.parse(read('package.json'))
  if (typeof version !== 'string' || !/^\d+\.\d+\.\d+$/.test(version) || /(^|\.)0\d/.test(version)) {
    throw new Error('package.json version must use the release format X.Y.Z.')
  }
  const lockText = read('package-lock.json')
  const lock = JSON.parse(lockText)
  const cargo = read('src-tauri/Cargo.toml')
  const cargoLock = read('src-tauri/Cargo.lock')
  const packageVersion = /(^\[package\][^[]*?\nversion\s*=\s*)"[^"]+"/m
  const lockedVersion = /(\[\[package\]\]\r?\nname = "code-launcher"\r?\nversion = )"[^"]+"/
  if (!packageVersion.test(cargo)) throw new Error('Cannot find the Cargo package version.')
  if (!lockedVersion.test(cargoLock)) throw new Error('Cannot find code-launcher in Cargo.lock.')

  function update(file, before, after) {
    if (before !== after) writeFileSync(path.join(root, file), after)
  }
  if (lock.version !== version || lock.packages[''].version !== version) {
    lock.version = lock.packages[''].version = version
    update('package-lock.json', lockText, JSON.stringify(lock, null, 2) + '\n')
  }
  update('src-tauri/Cargo.toml', cargo, cargo.replace(packageVersion, `$1"${version}"`))
  update('src-tauri/Cargo.lock', cargoLock, cargoLock.replace(lockedVersion, `$1"${version}"`))
  return version
}

const appleId = ['APPLE_ID', 'APPLE_PASSWORD', 'APPLE_TEAM_ID']
const apiKey = ['APPLE_API_ISSUER', 'APPLE_API_KEY', 'APPLE_API_KEY_PATH']

export function build(
  platform,
  {
    root = projectRoot,
    hostPlatform = process.platform,
    run = spawnSync,
    release = false,
    sourceEnv = process.env,
  } = {},
) {
  if (platform !== 'mac' || hostPlatform !== 'darwin') {
    throw new Error('Code Launcher requires macOS. Run build-mac.sh on a Mac.')
  }
  const [major, minor] = process.versions.node.split('.').map(Number)
  if (major < 22 || (major === 22 && minor < 12)) {
    throw new Error('Node.js 22.12 or later is required.')
  }
  const env = {
    ...sourceEnv,
    PATH: [path.join(homedir(), '.cargo/bin'), sourceEnv.PATH ?? ''].join(path.delimiter),
    CARGO_TARGET_DIR: path.join(root, 'packaging/.target/mac'),
  }
  if (release) {
    const identity = env.APPLE_SIGNING_IDENTITY?.trim()
    if (!identity || identity === '-') {
      throw new Error('Release requires APPLE_SIGNING_IDENTITY for a Developer ID Application certificate.')
    }
    if (![appleId, apiKey].some((keys) => keys.every((key) => env[key]?.trim()))) {
      throw new Error(
        `Release requires notarization credentials: ${appleId.join(' / ')} or ${apiKey.join(' / ')}.`,
      )
    }
  } else {
    // A local build should stay local even in a shell set up for distribution.
    for (const key of [...appleId, ...apiKey, 'APPLE_CERTIFICATE', 'APPLE_CERTIFICATE_PASSWORD'])
      delete env[key]
    env.APPLE_SIGNING_IDENTITY = '-'
    console.warn(
      'Local macOS build: ad-hoc signing only. Use --release for Developer ID signing and notarization.',
    )
  }

  function execute(command, args, capture = false) {
    const result = run(command, args, {
      cwd: root,
      env,
      stdio: capture ? 'pipe' : 'inherit',
      encoding: 'utf8',
    })
    if (result.error || result.status !== 0) {
      throw new Error(
        `${command} failed: ${result.error?.message || result.stderr || result.signal || result.status}`,
      )
    }
    return result.stdout ?? ''
  }
  const target = execute('rustc', ['-vV'], true).match(/^host:\s+(\S+)/m)?.[1]
  if (!/^(aarch64|x86_64)-apple-darwin$/.test(target)) {
    throw new Error('Install the native macOS Rust stable toolchain.')
  }
  const version = syncVersion(root)
  console.log(`Building ${product} ${version} for ${target}`)
  execute('npm', ['ci'])

  const bundleRoot = path.join(env.CARGO_TARGET_DIR, target, 'release/bundle')
  const dmgDir = path.join(bundleRoot, 'dmg')
  const appDir = path.join(bundleRoot, 'macos')
  // Discard only cached bundles, never the installers already exported to packaging/mac.
  for (const directory of [dmgDir, appDir]) rmSync(directory, { recursive: true, force: true })
  execute(process.execPath, [
    path.join(root, 'node_modules/@tauri-apps/cli/tauri.js'),
    'build',
    '--target',
    target,
    '--bundles',
    'app',
    'dmg',
  ])

  const app = path.join(appDir, `${product}.app`)
  execute('codesign', ['--verify', '--deep', '--strict', '--verbose=2', app])
  if (release) {
    execute('xcrun', ['stapler', 'validate', app])
    execute('spctl', ['--assess', '--type', 'execute', '--verbose=2', app])
  }
  const installers = readdirSync(dmgDir).filter((name) => name.endsWith('.dmg'))
  if (installers.length !== 1) throw new Error(`Expected one new DMG in ${dmgDir}.`)
  const installer = path.join(dmgDir, installers[0])
  execute('hdiutil', ['verify', installer])
  const output = path.join(root, 'packaging/mac', installers[0])
  mkdirSync(path.dirname(output), { recursive: true })
  copyFileSync(installer, output)
  console.log(`Installer: ${output}\nApplication: ${app}`)
  return output
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const flags = process.argv.slice(3)
    if (flags.some((flag) => flag !== '--release')) throw new Error('Usage: build.mjs mac [--release]')
    build(process.argv[2], { release: flags.includes('--release') })
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
