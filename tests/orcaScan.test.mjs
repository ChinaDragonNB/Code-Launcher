import assert from 'node:assert/strict'
import test from 'node:test'
import { inProject, mergeServices, orcaConfig, refreshProjects } from '../src/orcaScan.ts'

const project = { path: '/orca/Repo/dev', group: 'Repo', identity: 'a' }
const other = { ...project, path: '/orca/Repo/main', identity: 'b' }
const first = { id: 'first', cwd: project.path, name: 'Run', kind: 'node', runtime: 'node18' }
const second = { ...first, id: 'second', runtime: 'node22' }
const result = {
  items: [first, second].map((service) => ({ service, source: 'Code Launcher', inherited: true })),
}

test('replacing a worktree invalidates only its own results, even when the path is unchanged', () => {
  const old = {
    projects: [project, other],
    error: '',
    scans: new Map([
      [project.path, result],
      [other.path, { items: [] }],
    ]),
  }
  assert.equal(refreshProjects(old, [{ ...project }, { ...other }]), old)
  const next = refreshProjects(old, [{ ...project, identity: 'replacement' }, other])
  assert.equal(next.scans.has(project.path), false)
  assert.equal(next.scans.get(other.path), old.scans.get(other.path))
  assert.equal(mergeServices(next, []).detected.size, 0)
  assert.equal(refreshProjects(next, [project]).scans.size, 0)
})

test('the next poll retries failed scans and keeps successful scans', () => {
  const old = {
    projects: [project, other],
    error: '',
    scans: new Map([
      [project.path, result],
      [other.path, { items: [], error: 'temporarily unavailable' }],
    ]),
  }
  const next = refreshProjects(old, old.projects)
  assert.equal(next.scans.has(other.path), false)
  assert.equal(next.scans.get(project.path), result)
  assert.equal(refreshProjects(next, next.projects), next)
  assert.equal(refreshProjects(next, [], 'disconnected').scans.size, 0)
})

test('same-name variants stay visible and saving one only overrides its own suggestion', () => {
  const state = { projects: [project], error: '', scans: new Map([[project.path, result]]) }
  assert.deepEqual(mergeServices(state, []).byPath.get(project.path), [first, second])
  const edited = { ...first, name: 'Local' }
  const merged = mergeServices(state, [edited, { ...second, cwd: other.path, id: 'third' }])
  assert.deepEqual(merged.byPath.get(project.path), [edited, second])
  assert.deepEqual([...merged.detected.keys()], ['second'])
})

test('home-relative overrides stay in their worktree and hide only their own suggestion', () => {
  const tree = { ...project, path: '/Volumes/Home/alice/orca/Repo/dev', homePath: '~/orca/Repo/dev' }
  const edited = { ...first, cwd: tree.homePath, name: 'Edited' }
  const nested = { ...second, cwd: tree.homePath + '/api', id: 'nested' }
  const elsewhere = { ...second, cwd: tree.homePath + '-old', id: 'elsewhere' }
  const state = { projects: [tree], error: '', scans: new Map([[tree.path, result]]) }
  const merged = mergeServices(state, [edited, nested, elsewhere])
  assert.deepEqual(merged.regular, [elsewhere])
  assert.deepEqual(merged.orcaSaved, [edited, nested])
  assert.deepEqual(merged.byPath.get(tree.path), [edited, nested, second])
  assert.deepEqual([...merged.detected.keys()], ['second'])
  assert.equal(inProject(tree.path + '/api', tree), true)
  assert.equal(inProject(edited.cwd, project), false)
  assert.equal(inProject('/Volumes/Home/bob/orca/Repo/dev', tree), false)
})

test('Services and Projects exclude Orca saves and earlier manual imports from this workspace', () => {
  const ordinary = { ...first, id: 'regular', cwd: '/orca-old/Repo/dev' }
  const manual = orcaConfig({ ...first, id: 'manual' })
  const detached = { ...first, id: 'orca-detached', cwd: '/previous/Repo/dev' }
  const legacy = { ...second, id: 'legacy', cwd: project.path + '/api' }
  const saved = [ordinary, manual, detached, legacy]
  const discovery = { projects: [project], error: '', scans: new Map([[project.path, result]]) }
  const merged = mergeServices(discovery, saved, '/orca/')
  assert.deepEqual(merged.regular, [ordinary])
  assert.deepEqual(merged.orcaSaved, [manual, detached, legacy])
  assert.deepEqual(merged.byPath.get(project.path), [manual, legacy, first, second])
  assert.deepEqual(mergeServices(refreshProjects(discovery, []), saved, '/orca').regular, [ordinary])
  assert.deepEqual(mergeServices({ error: '', scans: new Map() }, saved, '/other').regular, [
    ordinary,
    legacy,
  ])
  assert.equal(orcaConfig(manual), manual)
  assert.equal(saved.length, 4)
})
