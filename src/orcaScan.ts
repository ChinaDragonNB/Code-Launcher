import type { Service } from './model'

export type Project = { path: string; homePath?: string; group: string; identity: string }
export type Detected = { service: Service; source: string; inherited: boolean }
export type ScanResult = { items: Detected[]; error?: string }
export type Discovery = {
  projects?: Project[]
  scans: Map<string, ScanResult>
  error: string
}

export function inProject(cwd: string, project: Project) {
  // Use the launcher's own home-relative alias, including for nonstandard home directories.
  const path = cwd.startsWith('~/') ? project.homePath : project.path
  return !!path && (cwd === path || cwd.startsWith(path + '/'))
}

// Older imports use plain UUIDs. New Orca configurations retain their ID
// prefix even when their worktree is removed or the folder is disconnected.
export function belongsToOrca(service: Service, root: string, projects?: Project[]) {
  if (service.id.startsWith('orca-')) return true
  const dir = root.replace(/\/+$/, '')
  if (dir && service.cwd.startsWith(dir + '/')) return true
  return projects?.some((project) => inProject(service.cwd, project)) ?? false
}

export function orcaConfig(service: Service): Service {
  return service.id.startsWith('orca-') ? service : { ...service, id: 'orca-' + service.id }
}

// Reuse successful scans across polls only while the same worktree exists.
// Failed requests get another try on the next poll, never in a tight loop.
export function refreshProjects(old: Discovery, projects: Project[], error = ''): Discovery {
  const same =
    old.error === error &&
    old.projects?.length === projects.length &&
    old.projects.every(
      (p, i) =>
        p.path === projects[i].path &&
        p.homePath === projects[i].homePath &&
        p.group === projects[i].group &&
        p.identity === projects[i].identity,
    )
  if (same && ![...old.scans.values()].some((scan) => scan.error !== undefined)) return old

  const identities = new Map(old.projects?.map((p) => [p.path, p.identity]))
  const scans = new Map<string, ScanResult>()
  for (const { path, identity } of projects) {
    const scan = old.scans.get(path)
    if (identities.get(path) === identity && scan && scan.error === undefined) scans.set(path, scan)
  }
  return { projects, scans, error }
}

export function mergeServices({ projects, scans }: Discovery, saved: Service[], root = '') {
  const byPath = new Map<string, Service[]>()
  const detected = new Map<string, Detected>()
  const regular: Service[] = []
  const orcaSaved: Service[] = []
  for (const service of saved) {
    if (belongsToOrca(service, root, projects)) orcaSaved.push(service)
    else regular.push(service)
  }
  const savedIds = new Set(orcaSaved.map((s) => s.id))
  for (const project of projects ?? []) {
    const { path } = project
    const rows = orcaSaved.filter((s) => inProject(s.cwd, project))
    for (const item of scans.get(path)?.items ?? []) {
      // The backend resolves overlapping entries. A name can be shared by
      // multiple configurations, only the saved ID overrides a suggestion.
      if (savedIds.has(item.service.id)) continue
      rows.push(item.service)
      detected.set(item.service.id, item)
    }
    byPath.set(path, rows)
  }
  return { byPath, detected, regular, orcaSaved }
}
