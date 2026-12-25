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

export function inProject(cwd: string, project: Pick<Project, 'path' | 'homePath'>, home = '') {
  const dir = normalized(cwd, home)
  const path = dir.startsWith('~/') ? project.homePath : project.path
  return !!path && (dir === path || dir.startsWith(path + '/'))
}

function sameTree(a: Worktree, b: Worktree) {
  return a.path === b.path && a.identity === b.identity
}

export function serviceInProject(service: Service, project: Project, home = '') {
  return (!service.worktree || sameTree(service.worktree, project)) && inProject(service.cwd, project, home)
}

// Older imports use plain UUIDs. New Orca configurations retain their ID
// prefix even when their worktree is removed or the folder is disconnected.
export function belongsToOrca(service: Service, root: string, projects?: Project[], home = '') {
  if (service.id.startsWith('orca-')) return true
  const dir = normalized(root, home)
  if (dir.startsWith('/') && dir !== '/' && normalized(service.cwd, home).startsWith(dir + '/')) return true
  return projects?.some((project) => inProject(service.cwd, project, home)) ?? false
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

// Reuse successful scans across polls only while the same worktree exists.
// Failed requests go behind existing work on the next poll.
export function refreshProjects(old: Discovery, projects: Project[], error = ''): Discovery {
  const same =
    old.error === error &&
    old.projects?.length === projects.length &&
    old.projects.every(
      (p, i) =>
        sameTree(p, projects[i]) && p.homePath === projects[i].homePath && p.group === projects[i].group,
    )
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

export function mergeServices({ projects, scans }: Discovery, saved: Service[], root = '', home = '') {
  const byPath = new Map<string, Service[]>()
  const detected = new Map<string, Detected>()
  const replaced = new Set<string>()
  const identities = new Map(projects?.map((p) => [p.path, p.identity]))
  const regular: Service[] = []
  const orcaSaved: Service[] = []
  for (const service of saved) {
    const tree = service.worktree
    if (tree && identities.has(tree.path) && identities.get(tree.path) !== tree.identity)
      replaced.add(service.id)
    if (belongsToOrca(service, root, projects, home)) orcaSaved.push(service)
    else regular.push(service)
  }
  const savedIds = new Set(orcaSaved.map((s) => s.id))
  for (const project of projects ?? []) {
    const { path } = project
    const rows = orcaSaved.filter((s) => serviceInProject(s, project, home))
    for (const item of scans.get(path)?.items ?? []) {
      // The backend resolves overlapping entries. A name can be shared by
      // multiple configurations, only the saved ID overrides a suggestion.
      if (savedIds.has(item.service.id)) continue
      if (item.service.worktree && !sameTree(item.service.worktree, project)) continue
      rows.push(item.service)
      detected.set(item.service.id, item)
    }
    byPath.set(path, rows)
  }
  return { byPath, detected, replaced, regular, orcaSaved }
}
