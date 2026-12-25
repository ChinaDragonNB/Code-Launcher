import assert from 'node:assert/strict'
import test from 'node:test'
import {
  bindService,
  finishScan,
  inProject,
  mergeServices,
  orcaConfig,
  refreshProjects,
  rescanProjects,
} from '../src/orcaScan.ts'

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

test('a replacement does not adopt the previous running service or its manual overrides', () => {
  const old = orcaConfig(first, project)
  const replacement = { ...project, identity: 'new' }
  const fresh = { ...second, id: 'orca-new' }
  const state = {
    projects: [replacement],
    error: '',
    scans: new Map([[project.path, { items: [{ service: fresh, source: 'JetBrains', inherited: false }] }]]),
  }
  const merged = mergeServices(state, [old], '/orca')
  assert.deepEqual(merged.byPath.get(project.path), [fresh])
  assert.deepEqual(merged.orcaSaved, [old])
  assert.deepEqual([...merged.replaced], [old.id])
  const running = new Set([old.id])
  assert.deepEqual(
    merged.byPath.get(project.path).filter((s) => running.has(s.id)),
    [],
  )
  assert.deepEqual(mergeServices({ ...state, projects: [project] }, [old]).byPath.get(project.path), [
    old,
    fresh,
  ])
})

test('batch actions use the normalized working directory, including home aliases and root escapes', () => {
  const a = { ...project, homePath: '~/orca/Repo/dev' }
  const b = { ...other, homePath: '~/orca/Repo/main' }
  const moved = { ...first, cwd: project.path + '/../main/./api//' }
  const alias = { ...second, cwd: '~/orca/Repo/dev/../main' }
  const outside = { ...first, id: 'outside', cwd: project.path + '/../../../elsewhere' }
  const state = { projects: [a, b], error: '', scans: new Map() }
  const merged = mergeServices(state, [moved, alias, outside], '/orca')
  assert.deepEqual(merged.byPath.get(a.path), [])
  assert.deepEqual(merged.byPath.get(b.path), [moved, alias])
  assert.deepEqual(merged.regular, [outside])
})

test('legacy home-relative imports stay isolated before discovery, after removal and after failed polls', () => {
  const home = '/Volumes/Home/alice'
  const tree = { ...project, path: home + project.path, homePath: '~' + project.path }
  const legacy = { ...first, cwd: tree.homePath + '/api' }
  const ordinary = { ...second, cwd: '~/orca/../elsewhere' }
  const start = { error: '', scans: new Map() }
  const found = refreshProjects(start, [tree])
  for (const state of [start, found, refreshProjects(found, []), refreshProjects(found, [], 'unavailable')]) {
    const merged = mergeServices(state, [legacy, ordinary], home + '/orca', home)
    assert.deepEqual(merged.orcaSaved, [legacy])
    assert.deepEqual(merged.regular, [ordinary])
  }
})

test('a failed project retries behind pending scans without starving slower projects', async () => {
  const third = { ...other, path: '/orca/Repo/third' }
  const projects = [project, other, third]
  let state = refreshProjects({ error: '', scans: new Map() }, projects)
  const failure = { items: [], error: 'unavailable' }
  state = finishScan(state, state.queue[0], failure)
  const slow = state.queue[0]
  assert.equal(slow.path, other.path)
  const { promise, resolve } = Promise.withResolvers()
  const response = promise.then((items) => {
    state = finishScan(state, slow, { items })
  })
  for (let i = 0; i < 4; i++) {
    state = refreshProjects(
      state,
      projects.map((p) => ({ ...p })),
    )
    assert.equal(state.queue[0], slow)
    assert.equal(state.queue.length, 3)
  }
  resolve(result.items)
  await response
  assert.equal(state.scans.get(other.path).items, result.items)
  assert.equal(state.queue[0].path, third.path)
  state = finishScan(state, state.queue[0], { items: [] })
  assert.equal(state.queue[0].path, project.path)
  state = finishScan(state, state.queue[0], failure)
  assert.deepEqual(state.queue, [])
  assert.equal(refreshProjects(state, projects).queue[0].path, project.path)
})

test('late scan results are discarded after replacement, removal, disconnection or manual refresh', () => {
  const initial = refreshProjects({ error: '', scans: new Map() }, [project])
  const old = initial.queue[0]
  for (const state of [
    refreshProjects(initial, [{ ...project, identity: 'new' }]),
    refreshProjects(initial, []),
    refreshProjects(initial, [], 'offline'),
    rescanProjects(initial),
    refreshProjects(refreshProjects(initial, []), [project]),
  ]) {
    assert.notEqual(state.queue[0], old)
    assert.equal(finishScan(state, old, result), state)
    assert.equal(state.scans.size, 0)
  }
})

test('editing keeps the old identity on replacement, but permits moving to another project', () => {
  const old = orcaConfig(first, project)
  const replacement = { ...project, identity: 'replacement' }
  assert.equal(bindService(old, replacement).worktree.identity, project.identity)
  assert.equal(bindService({ ...old, cwd: other.path }, other).worktree.identity, other.identity)
  assert.equal(bindService({ ...old, cwd: '/unrelated' }).worktree, undefined)
})
