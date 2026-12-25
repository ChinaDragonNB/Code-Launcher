import type { Service, Worktree } from './model'

export type Project = Worktree & { homePath?: string; group: string }
export type Detected = { service: Service; source: string; inherited: boolean }
export type ScanResult = { items: Detected[]; error?: string }
export type Discovery = {
  projects?: Project[]
  scans: Map<string, ScanResult>
  queue?: Worktree[]
  error: string
}

// Earlier versions stored a single absolute path under the same per-launcher key.
export function readRoots(value: string | null): string[] {
  if (!value) return []
  if (value.startsWith('/')) return uniqueRoots([value])
  try {
    const roots: unknown = JSON.parse(value)
    if (Array.isArray(roots)) return uniqueRoots(roots.filter((p) => typeof p === 'string'))
  } catch {
    // Ignore malformed preferences so the picker is still available.
  }
  return []
}

export function uniqueRoots(paths: string[]) {
  return [...new Set(paths.filter((p) => p.startsWith('/')).map((p) => p.replace(/\/+$/, '') || '/'))]
}

// Normalize without filesystem access so removing a checkout does not change
// the owner of saved configurations. Match config::expand's actual HOME.
function normalized(path: string, home: string) {
  path = path.trim()
  if (home && (path === '~' || path.startsWith('~/'))) path = home + path.slice(1)
  const parts: string[] = []
  for (const part of path.split('/')) {
    if (part === '..') parts.pop()
    else if (part && part !== '.') parts.push(part)
  }
  return (path.startsWith('/') ? '/' : '') + parts.join('/')
}

function containsDirectory(project: Pick<Project, 'path' | 'homePath'>, dir: string) {
  const path = dir.startsWith('~/') ? project.homePath : project.path
  return !!path && (dir === path || dir.startsWith(path + '/'))
}

export function inProject(cwd: string, project: Pick<Project, 'path' | 'homePath'>, home = '') {
  return containsDirectory(project, normalized(cwd, home))
}

export function closestProject(cwd: string, projects: Project[] = [], home = '') {
  const dir = normalized(cwd, home)
  let closest: Project | undefined
  for (const project of projects) {
    if ((!closest || project.path.length > closest.path.length) && containsDirectory(project, dir))
      closest = project
  }
  return closest
}

function sameTree(a: Worktree, b: Worktree) {
  return a.path === b.path && a.identity === b.identity
}

export function serviceProject(service: Service, projects: Project[] = [], home = '') {
  const tree = service.worktree
  if (!tree) return closestProject(service.cwd, projects, home)
  // A missing or replaced checkout must not expose its services in an ancestor.
  return projects.find((p) => sameTree(tree, p) && inProject(service.cwd, p, home))
}

export function applyBindings(saved: Service[], bindings: Record<string, Worktree>, home: string) {
  let next = saved
  saved.forEach((service, index) => {
    const tree = bindings[service.id]
    if (!tree || (service.worktree && !tree.path.startsWith(service.worktree.path + '/'))) return
    if (!inProject(service.cwd, tree, home)) return
    if (next === saved) next = [...saved]
    next[index] = { ...service, worktree: tree }
  })
  return next
}

// Older imports use plain UUIDs. New Orca configurations retain their ID
// prefix even when their worktree is removed or the folder is disconnected.
export function belongsToOrca(service: Service, roots: string[], projects?: Project[], home = '') {
  if (service.id.startsWith('orca-')) return true
  const cwd = normalized(service.cwd, home)
  for (const root of roots) {
    const dir = normalized(root, home)
    if (dir.startsWith('/') && dir !== '/' && cwd.startsWith(dir + '/')) return true
  }
  return projects?.some((project) => containsDirectory(project, cwd)) ?? false
}

// Keep the original binding at the same path, even if the checkout changed
// while editing. Only an explicit move may attach the service elsewhere.
export function bindService(service: Service, project?: Project, home = ''): Service {
  if (service.worktree && inProject(service.cwd, service.worktree, home)) return service
  if (project) return { ...service, worktree: token(project) }
  return service.worktree ? { ...service, worktree: undefined } : service
}

export function orcaConfig(item: Service, project?: Project, home = ''): Service {
  const service = bindService(item, project, home)
  const id = service.id.startsWith('orca-') ? service.id : 'orca-' + service.id
  return id === service.id ? service : { ...service, id }
}

// Queue entries double as request tokens. Keep the same object across unrelated
// polls, but allocate a new token after replacement, disconnect or manual rescan.
function token({ path, identity }: Project): Worktree {
  return { path, identity }
}

export function rescanProjects(old: Discovery): Discovery {
  return { ...old, scans: new Map(), queue: old.projects?.map(token) }
}

export function finishScan(old: Discovery, request: Worktree, result: ScanResult): Discovery {
  if (old.queue?.[0] !== request) return old
  return { ...old, queue: old.queue.slice(1), scans: new Map(old.scans).set(request.path, result) }
}

function sameProjects(old: Project[] | undefined, projects: Project[]) {
  return (
    old?.length === projects.length &&
    old.every(
      (p, i) =>
        sameTree(p, projects[i]) && p.homePath === projects[i].homePath && p.group === projects[i].group,
    )
  )
}

// Reuse successful scans across polls only while the same worktree exists.
// Failed requests go behind existing work on the next poll.
export function refreshProjects(old: Discovery, projects: Project[], error = ''): Discovery {
  const same = old.error === error && sameProjects(old.projects, projects)
  if (same && ![...old.scans.values()].some((scan) => scan.error !== undefined)) return old

  const identities = new Map(old.projects?.map((p) => [p.path, p.identity]))
  const scans = new Map<string, ScanResult>()
  const pending = new Map(projects.map((p) => [p.path, p]))
  const queue: Worktree[] = []
  for (const request of old.queue ?? []) {
    if (pending.get(request.path)?.identity === request.identity) {
      queue.push(request)
      pending.delete(request.path)
    }
  }
  for (const project of pending.values()) {
    const { path, identity } = project
    const scan = old.scans.get(path)
    if (identities.get(path) === identity && scan && scan.error === undefined) scans.set(path, scan)
    else queue.push(token(project))
  }
  return { projects, scans, queue, error }
}

type FolderResult = { projects: Project[]; error?: string }
export type WorkspaceScan = {
  roots: string[]
  results: Map<string, FolderResult>
  groups: { root: string; projects?: Project[]; error?: string }[]
  scan: Discovery
}

// Keep each folder's results, even when a parent and child discover the same
// checkout. Prefer the direct parent, then selection order for path aliases.
function groupWorkspaces(
  roots: string[],
  results: Map<string, FolderResult>,
  scan: Discovery,
): WorkspaceScan {
  const owners = new Map<string, { root: string; group: string }>()
  for (const root of roots) {
    for (const { path, group } of results.get(root)?.projects ?? []) {
      const previous = owners.get(path)
      if (!previous || (previous.group && !group)) owners.set(path, { root, group })
    }
  }
  const groups = roots.map((root) => {
    const result = results.get(root)
    const projects = result?.projects.filter((p) => owners.get(p.path)?.root === root)
    return { root, projects, error: result?.error }
  })
  return {
    roots,
    results,
    groups,
    scan: refreshProjects(
      scan,
      groups.flatMap((g) => g.projects ?? []),
    ),
  }
}

export function selectRoots(roots: string[], old?: WorkspaceScan) {
  const results = new Map(old?.results)
  for (const root of results.keys()) {
    if (!roots.includes(root)) results.delete(root)
  }
  return groupWorkspaces(roots, results, old?.scan ?? { error: '', scans: new Map() })
}

export function updateWorkspaces(old: WorkspaceScan, folders: (FolderResult & { root: string })[]) {
  let results = old.results
  for (const folder of folders) {
    if (!old.roots.includes(folder.root)) continue
    const previous = old.results.get(folder.root)
    if (
      previous?.error === folder.error &&
      sameProjects(previous?.projects, folder.projects) &&
      !folder.projects.some((p) => old.scan.scans.get(p.path)?.error !== undefined)
    )
      continue
    if (results === old.results) results = new Map(old.results)
    results.set(folder.root, folder)
  }
  return results === old.results ? old : groupWorkspaces(old.roots, results, old.scan)
}

export function mergeServices(
  { projects, scans }: Discovery,
  saved: Service[],
  roots: string[] = [],
  home = '',
) {
  const byPath = new Map<string, Service[]>(projects?.map((p) => [p.path, []]))
  const detected = new Map<string, Detected>()
  const replaced = new Set<string>()
  const identities = new Map(projects?.map((p) => [p.path, p.identity]))
  const regular: Service[] = []
  const orcaSaved: Service[] = []
  for (const service of saved) {
    const tree = service.worktree
    if (tree && identities.has(tree.path) && identities.get(tree.path) !== tree.identity)
      replaced.add(service.id)
    if (belongsToOrca(service, roots, projects, home)) {
      orcaSaved.push(service)
      const owner = serviceProject(service, projects, home)
      if (owner) byPath.get(owner.path)!.push(service)
    } else regular.push(service)
  }
  const savedIds = new Set(orcaSaved.map((s) => s.id))
  for (const project of projects ?? []) {
    const { path } = project
    const rows = byPath.get(path)!
    for (const item of scans.get(path)?.items ?? []) {
      // The backend resolves overlapping entries. A name can be shared by
      // multiple configurations, only the saved ID overrides a suggestion.
      if (savedIds.has(item.service.id)) continue
      if (item.service.worktree && !sameTree(item.service.worktree, project)) continue
      rows.push(item.service)
      detected.set(item.service.id, item)
    }
  }
  // Only services in live worktrees belong in the workspace counts.
  const workspaceServices = [...byPath.values()].flat()
  return { byPath, detected, replaced, regular, orcaSaved, workspaceServices }
}
