import { Fragment, useEffect, useMemo, useState, type Dispatch, type SetStateAction } from 'react'
import { ChevronDown, ChevronRight, Folder, FolderOpen, GitBranch, RefreshCw, Search, X } from 'lucide-react'
import { t } from './locale'
import { base, homePath, pick, request, type Service, type States, type Worktree } from './model'
import { NewServiceActions, type Add } from './Services'
import { Brand, SearchBox, StatusDot, Tool } from './ui'
import { orcaKey, type Space } from './Workspaces'
import {
  mergeServices,
  finishScan,
  rescanProjects,
  refreshProjects,
  type Detected,
  type Discovery,
  type Project,
  type ScanResult,
} from './orcaScan'
import './orca.css'

export function useOrca(
  { id: workspaceId, home }: Space,
  notify: (message: string) => void,
  active: boolean,
  saved: Service[] | undefined,
  setSaved: Dispatch<SetStateAction<Service[]>>,
) {
  const key = orcaKey(workspaceId)
  const [root, setRoot] = useState(() => localStorage.getItem(key) ?? '')
  const [discovery, setDiscovery] = useState<Discovery>({ error: '', scans: new Map() })
  const { projects, error, scans } = discovery
  const rescan = () => setDiscovery(rescanProjects)
  const ready = saved !== undefined

  useEffect(() => {
    if (!root || !ready) return
    let cancelled = false
    let pending = false
    async function refresh() {
      if (pending) return
      pending = true
      try {
        const { projects, bindings } = await request<{
          projects: Project[]
          bindings: Record<string, Worktree>
        }>('orca_projects', { cwd: root, workspaceId })
        if (cancelled) return
        if (Object.keys(bindings).length) {
          setSaved((old) => {
            if (!old.some((s) => !s.worktree && bindings[s.id])) return old
            return old.map((s) => (!s.worktree && bindings[s.id] ? { ...s, worktree: bindings[s.id] } : s))
          })
        }
        setDiscovery((old) => refreshProjects(old, projects))
      } catch (e) {
        if (cancelled) return
        setDiscovery((old) => refreshProjects(old, [], String(e)))
      } finally {
        pending = false
      }
    }
    void refresh()
    const timer = window.setInterval(refresh, 5000)
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
  }, [root, ready, workspaceId, setSaved])

  // Scan one tree at a time. Never merge an in-flight response into a new
  // workspace, a replacement worktree or a manually refreshed scan.
  const next = discovery.queue?.[0]
  useEffect(() => {
    if (!active || !next) return
    let cancelled = false
    const store = (result: ScanResult) => {
      if (cancelled) return
      setDiscovery((old) => finishScan(old, next, result))
    }
    request<Detected[]>('orca_services', { cwd: next.path, workspaceId })
      .then((items) => store({ items }))
      .catch((e) => store({ items: [], error: String(e) }))
    return () => {
      cancelled = true
    }
  }, [active, next, workspaceId])

  const services = useMemo(
    () => mergeServices(discovery, saved ?? [], root, home),
    [discovery, saved, root, home],
  )

  function change(path: string) {
    if (path === root) return
    if (path) localStorage.setItem(key, path)
    else localStorage.removeItem(key)
    setDiscovery({ error: '', scans: new Map() })
    setRoot(path)
  }

  async function choose() {
    try {
      const path = await pick()
      if (path) change(path)
    } catch (e) {
      notify(String(e))
    }
  }

  return { root, projects, error, choose, disconnect: () => change(''), scans, rescan, ...services }
}

type Orca = ReturnType<typeof useOrca>

export function OrcaTree({
  orca: { root, projects, error, choose, disconnect, scans, rescan, byPath, detected, orcaSaved },
  scope,
  select,
  states,
  current,
}: {
  orca: Orca
  scope: string
  select: (path: string, service?: Service) => void
  states: States
  current?: Service
}) {
  const [query, filter] = useState('')
  const [closed, collapse] = useState<string[]>([])
  const term = query.trim().toLowerCase()
  const rows = projects
    ?.map(({ group, path }) => {
      const match = [group, base(path)].join('/').toLowerCase().includes(term)
      const services = (byPath.get(path) ?? []).filter((s) => match || s.name.toLowerCase().includes(term))
      return { group, path, services, match }
    })
    .filter((p) => p.match || p.services.length)
  return (
    <>
      <div className="panel-head tree-head">
        <strong className="grow">Orca</strong>
        {root && (
          <>
            <Tool title={t('重新识别服务', 'Rescan Services')} onClick={rescan}>
              <RefreshCw />
            </Tool>
            <Tool title={t('更换 Orca 工作空间', 'Change Orca Workspace')} onClick={choose}>
              <FolderOpen />
            </Tool>
            <Tool title={t('断开 Orca 工作空间', 'Disconnect Orca Workspace')} onClick={disconnect}>
              <X />
            </Tool>
          </>
        )}
      </div>
      {!!orcaSaved.length && (
        <button
          className={'list-row root-row' + (!scope ? ' selected' : '')}
          aria-current={!scope}
          onClick={() => select('')}
        >
          <GitBranch size={15} />
          <span className="ellipsis grow">{t('已保存的 Orca 服务', 'Saved Orca Services')}</span>
          <small>{orcaSaved.length}</small>
        </button>
      )}
      {!root ? (
        <div className="tree-empty orca-empty">
          <FolderOpen size={24} />
          <p>{t('选择 Orca 工作空间以自动发现项目', 'Select an Orca workspace to discover projects.')}</p>
          <button className="btn" onClick={choose}>
            {t('选择工作空间…', 'Select Workspace…')}
          </button>
        </div>
      ) : (
        <>
          <div className="tree-search">
            <SearchBox
              query={query}
              set={filter}
              placeholder={t('搜索项目或服务', 'Search projects or services')}
            />
          </div>
          <div className="tree-list">
            <button className="list-row root-row" onClick={choose} title={root}>
              <FolderOpen size={16} />
              <span className="ellipsis grow">{base(root)}</span>
              <small>{projects?.length}</small>
            </button>
            {rows?.map(({ group, path, services }, index) => {
              const open = !!term || !closed.includes(path)
              const scan = scans.get(path)
              return (
                <Fragment key={path}>
                  {group && group !== rows[index - 1]?.group && (
                    <div className="row orca-group">
                      <Folder size={15} />
                      <strong className="ellipsis">{group}</strong>
                    </div>
                  )}
                  <div className={group ? 'orca-branch grouped' : 'orca-branch'}>
                    <div className="row">
                      <button
                        className="triangle"
                        aria-expanded={open}
                        disabled={!services.length || !!term}
                        aria-label={
                          open ? t('折叠服务', 'Collapse Services') : t('展开服务', 'Expand Services')
                        }
                        onClick={() => collapse(open ? [...closed, path] : closed.filter((p) => p !== path))}
                      >
                        {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                      </button>
                      <button
                        className={'list-row grow' + (scope === path && !current ? ' selected' : '')}
                        title={scan?.error || path}
                        aria-current={scope === path}
                        onClick={() => select(path)}
                      >
                        <GitBranch size={15} className="muted" />
                        <span className="ellipsis grow">{base(path)}</span>
                        <small>{scan ? (scan.error ? '!' : services.length) : '…'}</small>
                      </button>
                    </div>
                    {open &&
                      services.map((s) => (
                        <button
                          key={s.id}
                          className={'list-row tree-leaf' + (current?.id === s.id ? ' selected' : '')}
                          aria-current={current?.id === s.id}
                          title={[s.name, s.cwd, detected.get(s.id)?.source].filter(Boolean).join('\n')}
                          onClick={() => select(path, s)}
                        >
                          <Brand kind={s.kind} size={14} />
                          <span className="ellipsis grow">{s.name}</span>
                          <StatusDot status={states[s.id]} />
                        </button>
                      ))}
                  </div>
                </Fragment>
              )
            })}
            {!rows?.length && (
              <div className="tree-empty orca-empty" role="status">
                {error ||
                  (!rows
                    ? t('正在查找项目…', 'Looking for projects…')
                    : term
                      ? t('没有匹配的项目', 'No matching projects')
                      : t('暂无项目', 'No projects yet'))}
              </div>
            )}
          </div>
        </>
      )}
    </>
  )
}

export function OrcaOverview({
  orca,
  scope,
  showProjects,
  ...actions
}: Add & { orca: Orca; scope: string; showProjects: () => void }) {
  if (scope && !orca.scans.has(scope))
    return (
      <div className="center-message" role="status">
        {t('正在识别运行配置…', 'Scanning configurations…')}
      </div>
    )
  if (scope)
    return (
      <div className="welcome orca-welcome">
        <GitBranch size={40} />
        <h1 className="ellipsis">{base(scope)}</h1>
        <p className="ellipsis" title={scope}>
          {orca.scans.get(scope)?.error || t('未识别到服务 · ', 'No services found · ') + homePath(scope)}
        </p>
        <NewServiceActions {...actions} project />
      </div>
    )
  const hasProjects = !!orca.projects?.length
  return (
    <div className="welcome orca-welcome">
      <GitBranch size={40} />
      <h1>{t('Orca 工作空间', 'Orca Workspace')}</h1>
      <p>
        {orca.error ||
          (hasProjects
            ? t('从左侧选择工作树或自动识别的服务。', 'Select a worktree or a detected service on the left.')
            : t(
                '项目列表每 5 秒刷新一次，新建的工作树会自动出现。',
                'New worktrees appear automatically. The project list refreshes every 5 seconds.',
              ))}
      </p>
      <button className="btn primary" onClick={hasProjects ? showProjects : orca.choose}>
        {hasProjects ? <Search /> : <FolderOpen />}
        {hasProjects
          ? t('搜索项目', 'Find Project')
          : orca.root
            ? t('更换工作空间…', 'Change Workspace…')
            : t('选择工作空间…', 'Select Workspace…')}
      </button>
    </div>
  )
}
