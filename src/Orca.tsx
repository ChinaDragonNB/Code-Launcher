import { Fragment, useEffect, useMemo, useState, type Dispatch, type SetStateAction } from 'react'
import {
  ArrowLeftRight,
  ChevronDown,
  ChevronRight,
  Folder,
  FolderOpen,
  GitBranch,
  PanelLeftOpen,
  Plus,
  RefreshCw,
  X,
} from 'lucide-react'
import { localize, t, type NativeMessage } from './locale'
import { base, homePath, pick, pickFolders, request, type Service, type States, type Worktree } from './model'
import { NewServiceActions, type Add } from './Services'
import { Brand, StatusDot, Tool } from './ui'
import { orcaKey, type Space } from './Workspaces'
import {
  applyBindings,
  mergeServices,
  finishScan,
  rescanProjects,
  readRoots,
  selectRoots,
  uniqueRoots,
  updateWorkspaces,
  type Detected,
  type WorkspaceScan,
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
  const [state, setState] = useState(() => selectRoots(readRoots(localStorage.getItem(key))))
  const { roots, groups, scan } = state
  const { projects, scans } = scan
  const rescan = () => setState((old) => ({ ...old, scan: rescanProjects(old.scan) }))
  const ready = saved !== undefined

  useEffect(() => {
    if (!ready) return
    let cancelled = false
    let pending = false
    async function refresh() {
      if (pending) return
      pending = true
      try {
        const { folders, bindings } = await request<{
          folders: { root: string; projects: Project[]; error?: NativeMessage }[]
          bindings: Record<string, Worktree>
        }>('orca_projects', { roots, workspaceId })
        if (cancelled) return
        const results = folders.map(({ root, projects, error }) => ({
          root,
          projects,
          error: error && localize(error),
        }))
        if (Object.keys(bindings).length) setSaved((old) => applyBindings(old, bindings, home))
        setState((old) => updateWorkspaces(old, results))
      } catch (e) {
        if (cancelled) return
        const failed = roots.map((root) => ({ root, projects: [], error: String(e) }))
        setState((old) => updateWorkspaces(old, failed))
      } finally {
        pending = false
      }
    }
    // An empty selection also invalidates any in-flight native observation.
    void refresh()
    const timer = roots.length ? window.setInterval(refresh, 5000) : undefined
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
  }, [roots, ready, workspaceId, setSaved, home])

  // Scan one tree at a time. Never merge an in-flight response into a new
  // workspace, a replacement worktree or a manually refreshed scan.
  const next = scan.queue?.[0]
  useEffect(() => {
    if (!active || !next) return
    let cancelled = false
    const store = (result: ScanResult) => {
      if (cancelled) return
      setState((old) => ({ ...old, scan: finishScan(old.scan, next, result) }))
    }
    request<Detected[]>('orca_services', { cwd: next.path, workspaceId })
      .then((items) => store({ items }))
      .catch((e) => store({ items: [], error: String(e) }))
    return () => {
      cancelled = true
    }
  }, [active, next, workspaceId])

  const services = useMemo(() => mergeServices(scan, saved ?? [], roots, home), [scan, saved, roots, home])

  function change(paths: string[]) {
    if (paths.length) localStorage.setItem(key, JSON.stringify(paths))
    else localStorage.removeItem(key)
    setState((old) => selectRoots(paths, old))
  }

  async function choose() {
    try {
      const paths = await pickFolders()
      if (!paths?.length) return
      const next = uniqueRoots([...roots, ...paths])
      if (next.length === roots.length) {
        notify(t('所选工作空间已添加', 'The selected workspaces are already listed.'))
        return
      }
      change(next)
    } catch (e) {
      notify(String(e))
    }
  }

  async function replace(root: string) {
    try {
      const path = await pick()
      if (!path || path === root) return
      const next = uniqueRoots(roots.map((r) => (r === root ? path : r)))
      if (next.length < roots.length) {
        notify(t('该工作空间已添加', 'This workspace is already listed.'))
        return
      }
      change(next)
    } catch (e) {
      notify(String(e))
    }
  }

  const disconnect = (root: string) => change(roots.filter((r) => r !== root))
  return { roots, groups, projects, choose, replace, disconnect, scans, rescan, ...services }
}

type TreeProps = {
  orca: ReturnType<typeof useOrca>
  scope: string
  select: (path: string, service?: Service) => void
  states: States
  current?: Service
}

export function OrcaTree(props: TreeProps) {
  const { roots, groups, choose, replace, disconnect, rescan } = props.orca
  return (
    <>
      <div className="panel-head tree-head">
        <strong className="grow">Worktree</strong>
        {roots.length > 0 && (
          <>
            <Tool title={t('添加工作空间', 'Add Workspace')} onClick={choose}>
              <Plus />
            </Tool>
            <Tool title={t('重新识别服务', 'Rescan Services')} onClick={rescan}>
              <RefreshCw />
            </Tool>
          </>
        )}
      </div>
      {!roots.length ? (
        <button className="worktree-picker" onClick={choose}>
          <FolderOpen size={16} />
          {t('选择工作空间…', 'Select Workspace…')}
        </button>
      ) : (
        <>
          <section className="worktree-workspaces" aria-label={t('已选工作空间', 'Selected workspaces')}>
            {roots.map((root) => (
              <div className="worktree-workspace" key={root} title={root}>
                <div className="row">
                  <FolderOpen size={16} />
                  <strong className="grow ellipsis">{base(root)}</strong>
                  <Tool
                    title={t('更换工作空间', 'Change Workspace') + ' · ' + base(root)}
                    onClick={() => replace(root)}
                  >
                    <ArrowLeftRight />
                  </Tool>
                  <Tool
                    title={t('移除工作空间', 'Remove Workspace') + ' · ' + base(root)}
                    onClick={() => disconnect(root)}
                  >
                    <X />
                  </Tool>
                </div>
                <small className="ellipsis">{homePath(root)}</small>
              </div>
            ))}
          </section>
          <div className="tree-list">
            {groups.map((group) => (
              <WorkspaceGroup key={group.root} {...props} group={group} />
            ))}
          </div>
        </>
      )}
    </>
  )
}

function WorkspaceGroup({
  orca: { roots, scans, byPath, detected },
  group: { root, projects, error },
  scope,
  select,
  states,
  current,
}: TreeProps & { group: WorkspaceScan['groups'][number] }) {
  const [expanded, expand] = useState(true)
  const [closed, collapse] = useState<string[]>([])
  const sameName = roots.some((r) => r !== root && base(r) === base(root))
  return (
    <section className="worktree-group">
      <button className="list-row" title={root} aria-expanded={expanded} onClick={() => expand(!expanded)}>
        {expanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
        <span className="grow">
          <strong className="ellipsis">{base(root)}</strong>
          {sameName && (
            <small className="ellipsis">{homePath(root.slice(0, root.lastIndexOf('/')) || '/')}</small>
          )}
        </span>
        <small>{error ? '!' : (projects?.length ?? '…')}</small>
      </button>
      {expanded && (
        <>
          {projects?.map(({ group, path }, index) => {
            const services = byPath.get(path) ?? []
            const open = !closed.includes(path)
            const scan = scans.get(path)
            return (
              <Fragment key={path}>
                {group && group !== projects[index - 1]?.group && (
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
                      disabled={!services.length}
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
          {!projects?.length && (
            <div className="worktree-message" role="status">
              {error ||
                (!projects
                  ? t('正在查找工作树…', 'Looking for worktrees…')
                  : t('未找到工作树', 'No worktrees found'))}
            </div>
          )}
        </>
      )}
    </section>
  )
}

export function OrcaOverview({
  orca,
  scope,
  showTree,
  ...actions
}: Add & Pick<TreeProps, 'orca' | 'scope'> & { showTree?: () => void }) {
  if (!orca.roots.length)
    return (
      <div className="welcome orca-welcome">
        <GitBranch size={40} />
        <h1>{t('选择 Worktree 工作空间', 'Select Worktree Folders')}</h1>
        <p>
          {t(
            '选择一个或多个存放工作树的文件夹，自动识别其中的项目和服务。',
            'Choose one or more folders containing your worktrees to discover projects and services.',
          )}
        </p>
        <button className="btn primary" onClick={orca.choose}>
          <FolderOpen />
          {t('选择工作空间…', 'Select Workspace…')}
        </button>
      </div>
    )
  const hasProjects = !!orca.projects?.length
  if (scope ? !orca.scans.has(scope) : !hasProjects && orca.groups.some((g) => !g.projects))
    return (
      <div className="center-message" role="status">
        {scope
          ? t('正在识别运行配置…', 'Scanning configurations…')
          : t('正在查找工作树…', 'Looking for worktrees…')}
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
  return (
    <div className="welcome orca-welcome">
      <GitBranch size={40} />
      <h1>Worktree</h1>
      <p>
        {hasProjects
          ? t('从侧栏选择工作树或服务。', 'Select a worktree or service in the sidebar.')
          : t(
              '未找到工作树。请检查工作空间目录，新建的工作树会自动出现。',
              'No worktrees found. Check the selected folders. New worktrees will appear automatically.',
            )}
      </p>
      {!hasProjects && (
        <button className="btn" onClick={orca.choose}>
          <FolderOpen />
          {t('添加工作空间…', 'Add Workspace…')}
        </button>
      )}
      {showTree && (
        <button className="btn" onClick={showTree}>
          <PanelLeftOpen />
          {t('显示侧栏', 'Show Sidebar')}
        </button>
      )}
    </div>
  )
}
