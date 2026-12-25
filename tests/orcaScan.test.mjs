import assert from 'node:assert/strict'
import test from 'node:test'
import {
  applyBindings,
  bindService,
  closestProject,
  finishScan,
  inProject,
  mergeServices,
  orcaConfig,
  readRoots,
  refreshProjects,
  rescanProjects,
  selectRoots,
  serviceProject,
  uniqueRoots,
  updateWorkspaces,
} from '../src/orcaScan.ts'

const project = { path: '/orca/Repo/dev', group: 'Repo', identity: 'a' }
const other = { ...project, path: '/orca/Repo/main', identity: 'b' }
const first = { id: 'first', cwd: project.path, name: 'Run', kind: 'node', runtime: 'node18' }
const second = { ...first, id: 'second', runtime: 'node22' }
const result = {
  items: [first, second].map((service) => ({ service, source: 'Code Launcher', inherited: true })),
}

test('workspace preferences accept the old path and keep unique folders in selection order', () => {
  assert.deepEqual(readRoots('/Old Workspace/'), ['/Old Workspace'])
  const paths = ['/one/Dev', '/two/Dev', '/one/Dev/']
  assert.deepEqual(uniqueRoots(paths), ['/one/Dev', '/two/Dev'])
  assert.deepEqual(readRoots(JSON.stringify([...paths, null, 4, ''])), ['/one/Dev', '/two/Dev'])
  assert.deepEqual(readRoots(null), [])
  assert.deepEqual(readRoots('[broken'), [])
})

test('workspaces group by path in selection order even with identical names and out-of-order polls', () => {
  const roots = ['/one/Dev', '/two/Dev']
  const [a, b] = roots.map((root) => ({ ...project, path: root + '/Repo/dev' }))
  const saved = [
    { ...first, cwd: a.path },
    { ...second, cwd: b.path },
  ]
  let state = selectRoots(roots)
  assert.deepEqual(mergeServices(state.scan, saved, roots).regular, [])
  state = updateWorkspaces(state, [{ root: roots[1], projects: [b] }])
  const request = state.scan.queue[0]
  state = updateWorkspaces(state, [{ root: roots[0], projects: [a] }])
  assert.deepEqual(
    state.groups.map((g) => [g.root, g.projects]),
    [
      [roots[0], [a]],
      [roots[1], [b]],
    ],
  )
  assert.deepEqual(state.scan.projects, [a, b])
  assert.equal(state.scan.queue[0], request)
  assert.equal(updateWorkspaces(state, [{ root: roots[0], projects: [{ ...a }] }]), state)
  assert.deepEqual(mergeServices(state.scan, saved, roots).workspaceServices, saved)
  state = { ...state, scan: finishScan(state.scan, request, { items: [] }) }
  const cache = state.scan.scans.get(b.path)
  const stale = state.scan.queue[0]
  state = updateWorkspaces(state, [{ root: roots[0], projects: [], error: 'unavailable' }])
  assert.equal(state.groups[0].error, 'unavailable')
  assert.deepEqual(state.scan.projects, [b])
  assert.equal(finishScan(state.scan, stale, result), state.scan)
  state = selectRoots([roots[1]], state)
  assert.equal(state.scan.scans.get(b.path), cache)
  assert.equal(updateWorkspaces(state, [{ root: roots[0], projects: [a] }]), state)
  assert.deepEqual(mergeServices(state.scan, saved, state.roots).regular, [saved[0]])
  assert.equal(selectRoots([], state).scan.scans.size, 0)
})

test('overlapping workspace folders share one scan and removing the direct parent restores the outer group', () => {
  const roots = ['/orca', '/orca/Repo']
  const direct = { ...project, group: '' }
  let state = updateWorkspaces(selectRoots(roots), [{ root: roots[0], projects: [project] }])
  const request = state.scan.queue[0]
  state = updateWorkspaces(state, [{ root: roots[1], projects: [direct] }])
  assert.deepEqual(
    state.groups.map((group) => group.projects),
    [[], [direct]],
  )
  assert.deepEqual(state.scan.queue, [request])
  assert.equal(state.scan.queue[0], request)
  state = { ...state, scan: finishScan(state.scan, request, result) }
  assert.deepEqual(mergeServices(state.scan, [], roots).workspaceServices, [first, second])
  state = selectRoots([roots[0]], state)
  assert.deepEqual(state.groups[0].projects, [project])
  assert.equal(state.scan.scans.get(project.path), result)
  assert.equal(selectRoots(roots, state).groups[1].projects, undefined)
})

test('nested worktrees own legacy services and copies once, regardless of folder order', () => {
  const home = '/Users/dev'
  const outer = { path: home + '/trees/A', group: '', identity: 'outer' }
  const inner = { path: outer.path + '/B', group: '', identity: 'inner' }
  const legacy = { ...first, cwd: '~/trees/A/B/src/../api' }
  const sibling = { ...second, cwd: inner.path + '-old' }
  const folders = [
    { root: home + '/trees', projects: [outer] },
    { root: outer.path, projects: [inner] },
  ]
  for (const order of [folders, [...folders].reverse()]) {
    const roots = order.map((f) => f.root)
    const { scan } = updateWorkspaces(selectRoots(roots), folders)
    const owner = closestProject(legacy.cwd, scan.projects, home)
    assert.equal(owner, inner)
    const copy = orcaConfig({ ...legacy, id: 'copy' }, owner, home)
    assert.equal(copy.worktree.path, inner.path)
    assert.equal(serviceProject(copy, scan.projects, home), inner)
    const merged = mergeServices(scan, [legacy, sibling, copy], roots, home)
    assert.deepEqual(merged.byPath.get(outer.path), [sibling])
    assert.deepEqual(merged.byPath.get(inner.path), [legacy, copy])
    assert.equal(merged.workspaceServices.length, 3)
    const replaced = refreshProjects(scan, [outer, { ...inner, identity: 'new' }])
    assert.equal(serviceProject(copy, replaced.projects, home), undefined)
    assert.deepEqual(mergeServices(replaced, [copy], roots, home).workspaceServices, [])
  }
})

test('a new nested folder can refine an observation without adopting a replacement or a parent', () => {
  const outer = { path: '/orca/Repo', identity: 'outer' }
  const inner = { path: project.path, identity: project.identity }
  const observed = applyBindings([first], { first: outer }, '')
  const nested = applyBindings(observed, { first: inner }, '')
  assert.equal(nested[0].worktree, inner)
  assert.equal(observed[0].worktree, outer)
  assert.equal(applyBindings(nested, { first: outer }, ''), nested)
  assert.equal(applyBindings(nested, { first: { ...inner, identity: 'new' } }, ''), nested)
  assert.equal(applyBindings(nested, { first: inner }, ''), nested)
  const moved = [{ ...first, cwd: '/outside' }]
  assert.equal(applyBindings(moved, { first: inner }, ''), moved)
})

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
  const merged = mergeServices(discovery, saved, ['/orca/'])
  assert.deepEqual(merged.regular, [ordinary])
  assert.deepEqual(merged.orcaSaved, [manual, detached, legacy])
  assert.deepEqual(merged.byPath.get(project.path), [manual, legacy, first, second])
  assert.deepEqual(mergeServices(refreshProjects(discovery, []), saved, ['/orca']).regular, [ordinary])
  assert.deepEqual(mergeServices({ error: '', scans: new Map() }, saved, ['/other']).regular, [
    ordinary,
    legacy,
  ])
  assert.equal(orcaConfig(manual), manual)
  assert.equal(saved.length, 4)
})

test('Worktree totals follow the selected folder and include detected services only once', () => {
  const local = orcaConfig(first, project)
  const remote = { path: '/other/Repo/dev', group: 'Repo', identity: 'remote' }
  const elsewhere = orcaConfig({ ...first, id: 'other', cwd: remote.path }, remote)
  const saved = [local, elsewhere]
  const empty = { error: '', scans: new Map() }
  const found = refreshProjects(empty, [project])
  const scanned = finishScan(found, found.queue[0], {
    items: [{ service: local, source: 'JetBrains', inherited: false }, result.items[1]],
  })
  assert.deepEqual(mergeServices(empty, saved).workspaceServices, [])
  assert.deepEqual(mergeServices(scanned, saved, ['/orca']).workspaceServices, [local, second])
  assert.deepEqual(mergeServices(refreshProjects(scanned, []), saved, ['/orca']).workspaceServices, [])
  const changed = mergeServices(refreshProjects(empty, [remote]), saved, ['/other'])
  assert.deepEqual(changed.workspaceServices, [elsewhere])
  assert.deepEqual(changed.byPath.get(remote.path), [elsewhere])
  assert.deepEqual(mergeServices(empty, saved).orcaSaved, saved)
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
  const merged = mergeServices(state, [old], ['/orca'])
  assert.deepEqual(merged.byPath.get(project.path), [fresh])
  assert.deepEqual(merged.workspaceServices, [fresh])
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
  const merged = mergeServices(state, [moved, alias, outside], ['/orca'])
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
    const merged = mergeServices(state, [legacy, ordinary], [home + '/orca'], home)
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
