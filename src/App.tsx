import { t } from './locale'
import { FullscreenControls } from './FullscreenControls'
import { isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  listSpaces,
  selectionKey,
  spaceMenu,
  changeSpace,
  WorkspaceDialog,
  type Space,
  type SpacePrompt,
} from './Workspaces'
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type MouseEvent,
  type PointerEvent,
} from 'react'
import {
  Cpu,
  OctagonX,
  MemoryStick,
  ChevronDown,
  ChevronRight,
  CirclePlay,
  CopyPlus,
  EllipsisVertical,
  Folder,
  FolderInput,
  FolderOpen,
  Layers3,
  Hammer,
  Laptop,
  Monitor,
  Pencil,
  Play,
  Plus,
  RotateCw,
  Search,
  Settings as Gear,
  Square,
  SquareTerminal,
  Trash2,
  X,
} from 'lucide-react'
import {
  base,
  create,
  homePath,
  matches,
  pick,
  request,
  type Action,
  type Scan,
  type Service,
  type States,
} from './model'
import { Config, Importer } from './Config'
import { Services, Tree, Welcome, type View } from './Services'
import { Brand, Dialog, Menu, Tool, type Item, type Popup, type ShowMenu } from './ui'
import { Console } from './Console'
import mark from './mark.svg'
import { Settings } from './Settings'
import { Subscription } from './Subscription'
import { loadPreferences, region, decorate, locale } from './preferences'

type Modal =
  | { type: 'edit'; value: Service }
  | { type: 'import'; cwd: string; scan: Scan }
  | { type: 'settings' }
  | { type: 'subscription' }
  | { type: 'workspace'; spaces: Space[]; prompt: SpacePrompt }
  | { type: 'remove'; items: Service[] }
const isSample = (s: Service) => s.cwd.includes('/dev.codelauncher.desktop/samples/')
const running = (s: Service, states: States) => !!states[s.id]?.active
const store = localStorage

export function App() {
  const [unlocked, setUnlocked] = useState(isTauri() && location.hash === '#workspace')
  return unlocked ? (
    <WorkspaceWindow lock={() => setUnlocked(false)} />
  ) : (
    <Subscription startup enter={() => setUnlocked(true)} />
  )
}

function WorkspaceWindow({ lock }: { lock: () => void }) {
  const [space, setSpace] = useState<Space>()
  const [error, fail] = useState('')
  const refreshSpace = useCallback(async () => {
    const current = (await listSpaces()).find((item) => item.current)
    if (!current) throw new Error(t('无法打开工作空间', 'Unable to open workspace'))
    setSpace(current)
  }, [])
  useEffect(() => {
    refreshSpace().catch((e) => fail(String(e)))
  }, [refreshSpace])
  if (!space)
    return error ? (
      <div role="alert" className="center-message">
        {error}
      </div>
    ) : null
  return <Workspace key={space.id} space={space} refreshSpace={refreshSpace} lock={lock} />
}

function Workspace({
  lock,
  space,
  refreshSpace,
}: {
  lock: () => void
  space: Space
  refreshSpace: () => Promise<void>
}) {
  const activeKey = selectionKey(space.id)
  const [data, setData] = useState<Service[]>([])
  const [ready, loaded] = useState(false)
  const [states, update] = useState<States>({})
  const [chosen, choose] = useState<string>(store[activeKey] ?? '')
  const [preferences, setPreferences] = useState(loadPreferences)
  const loc = region(preferences)
  const [view, setView] = useState<View>('type')
  const [scope, setScope] = useState('')
  const [query, filter] = useState('')
  const [side, toggleSide] = useState(true)
  const [bottom, toggleBottom] = useState(true)
  const [max, maximize] = useState(false)
  const [width, resize] = useState(Number(store.treeWidth) || 292)
  const [height, resizeLog] = useState(Number(store.consoleHeight) || 292)
  const [menu, popup] = useState<Popup>()
  const [modal, dialog] = useState<Modal>()
  const [quit, setQuit] = useState<'ask' | 'exiting'>()
  const [quitSpaces, setQuitSpaces] = useState<string[]>([])
  const [scanning, scan] = useState(false)
  const [changing, setChanging] = useState(false)
  const handleMenu = useEffectEvent((action: string) => {
    if (quit || modal || scanning || changing) return
    popup(undefined)
    if (action === 'subscription') dialog({ type: 'subscription' })
    if (action === 'settings') dialog({ type: 'settings' })
  })
  useEffect(() => {
    if (!isTauri()) return
    const native = getCurrentWindow()
    const menu = native.listen<string>('app-menu', ({ payload }) => handleMenu(payload))
    const sdk = listen('sdk-changed', () => setData((old) => old.map((service) => ({ ...service }))))
    const stop = native.listen<string[]>('quit-requested', ({ payload }) => {
      popup(undefined)
      setQuitSpaces(payload)
      setQuit((prev) => prev ?? 'ask')
    })
    return () => {
      void sdk.then((unlisten) => unlisten())
      void menu.then((unlisten) => unlisten())
      void stop.then((unlisten) => unlisten())
    }
  }, [])
  const cancelQuit = () => {
    if (quit === 'ask') setQuit(undefined)
  }
  const [notice, showNotice] = useState('')
  const toastTimer = useRef<number>(undefined)
  const revision = useRef(0)

  const notify = useCallback((text: string) => {
    showNotice(text)
    window.clearTimeout(toastTimer.current)
    toastTimer.current = window.setTimeout(() => showNotice(''), 4600)
  }, [])
  const language = locale(preferences)
  useEffect(() => {
    if (!isTauri()) return
    request('menu_language', { english: language === 'en-US' }).catch((e) => notify(String(e)))
  }, [language, notify])
  const refresh = useCallback(async () => {
    const rev = ++revision.current
    const result = await request<States>('statuses', { workspaceId: space.id })
    if (revision.current === rev) update(result)
  }, [space.id])
  useEffect(() => {
    request<Service[]>('list', { workspaceId: space.id })
      .then(setData)
      .then(refresh)
      .catch((e) => notify(String(e)))
      .finally(() => loaded(true))
  }, [notify, refresh, space.id])
  const runningCount = data.filter((s) => running(s, states)).length
  useEffect(() => {
    if (!runningCount) return
    const timer = window.setInterval(() => refresh().catch((e) => notify(String(e))), 450)
    return () => clearInterval(timer)
  }, [refresh, notify, runningCount])
  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    const sync = (event: StorageEvent) => {
      if (event.key !== 'appearance') return
      const next = loadPreferences()
      decorate(next, media.matches)
      setPreferences(next)
    }
    window.addEventListener('storage', sync)
    const updateAppearance = () => decorate(preferences, media.matches)
    updateAppearance()
    media.addEventListener('change', updateAppearance)
    return () => {
      window.removeEventListener('storage', sync)
      media.removeEventListener('change', updateAppearance)
    }
  }, [preferences])
  const totals = Object.values(states).reduce(
    (total, s) => {
      if (s?.active) {
        total.cpu += s.cpu
        total.rss += s.rss
      }
      return total
    },
    { cpu: 0, rss: 0 },
  )
  const format = (n: number) => n.toLocaleString(loc, { minimumFractionDigits: 1, maximumFractionDigits: 1 })
  const memory =
    totals.rss >= 1048576 ? format(totals.rss / 1048576) + ' GB' : format(totals.rss / 1024) + ' MB'

  const filtered = data.filter((s) => {
    const st = states[s.id]
    const q = query.trim().replace(/^:/, '')
    const port = st && [...st.ports, ...st.udp].some((p) => String(p).includes(q))
    return (matches(s, query) || port) && (view !== 'running' || running(s, states))
  })
  const rows = filtered.filter((s) => !scope || (view === 'project' ? s.cwd : s.kind) === scope)
  const current = rows.find((s) => s.id === chosen)
  const active = current && running(current, states)
  const stopping = current && states[current.id]?.phase === 'stopping'
  const samples = data.filter(isSample)
  const closeMenu = useCallback(() => popup(undefined), [])
  const close = () => dialog(undefined)
  const showMenu: ShowMenu = (e, items, right = false) => {
    e.preventDefault()
    const b = e.currentTarget.getBoundingClientRect()
    const mouse = e.type === 'contextmenu'
    popup({
      x: mouse ? e.clientX : right ? b.right : b.left,
      y: mouse ? e.clientY : b.bottom + 3,
      items,
      right,
    })
  }
  function selectGroup(key: string) {
    setScope(key)
    choose('')
    store.removeItem(activeKey)
    maximize(false)
  }
  function reset() {
    filter('')
    selectGroup('')
    if (view === 'running') setView('type')
  }
  function select(s: Service) {
    if (scope && (view === 'project' ? s.cwd : s.kind) !== scope) setScope('')
    choose(s.id)
    store[activeKey] = s.id
  }
  function switchView(v: View) {
    if (side && view === v) toggleSide(false)
    else {
      setView(v)
      toggleSide(true)
      setScope('')
      filter('')
    }
  }
  function add(cwd = '') {
    dialog({ type: 'edit', value: create('spring', cwd) })
  }
  function custom() {
    edit(create('shell'))
  }
  function edit(s: Service) {
    dialog({ type: 'edit', value: s })
  }
  function remove(items: Service[]) {
    dialog({ type: 'remove', items })
  }
  async function persist(next: Service[]) {
    await request('save', { workspaceId: space.id, configs: next })
    setData(next)
  }
  async function run(items: Service[], action: Action) {
    const targets = items.filter((s) =>
      action === 'restart'
        ? states[s.id]?.phase !== 'stopping'
        : action === 'stop'
          ? running(s, states)
          : !running(s, states),
    )
    if (!targets.length) return
    if (targets.length === 1 || !current || !targets.includes(current)) select(targets[0])
    if (action !== 'stop') toggleBottom(true)
    const results = await Promise.allSettled(
      targets.map((s) => request('control', { workspaceId: space.id, id: s.id, action })),
    )
    const failed = results.find((r) => r.status === 'rejected')
    if (failed?.status === 'rejected') notify(String(failed.reason))
    await refresh()
  }
  async function commit(items: Service[], start: boolean) {
    const next = [...data]
    for (const s of items) {
      const index = next.findIndex((c) => c.id === s.id)
      if (index < 0) next.push(s)
      else next[index] = s
    }
    await persist(next)
    close()
    reset()
    select(items[0])
    toggleBottom(true)
    maximize(false)
    if (start) await run(items, 'start')
  }
  async function importProject() {
    try {
      const cwd = await pick()
      if (!cwd) return
      scan(true)
      const result = await request<Scan>('inspect', { cwd })
      dialog({ type: 'import', scan: result, cwd })
    } catch (e) {
      notify(String(e))
    } finally {
      scan(false)
    }
  }
  async function sample() {
    setChanging(true)
    close()
    try {
      const items = await request<Service[]>('samples')
      await commit(items, false)
      notify(
        t('已载入 5 个示例服务，可在设置中一键移除', 'Loaded 5 sample services. Remove them in Settings.'),
      )
    } catch (e) {
      notify(String(e))
    } finally {
      setChanging(false)
    }
  }
  function reveal(s: Service, port?: number) {
    request('reveal', { workspaceId: space.id, id: s.id, port: port ?? null }).catch((e) => notify(String(e)))
  }
  function focusSearch() {
    toggleSide(true)
    requestAnimationFrame(() => document.querySelector<HTMLInputElement>('.tree-search input')?.focus())
  }
  const configItems: Item[] = [
    { label: t('自定义启动…', 'Custom Command…'), icon: <SquareTerminal />, shortcut: '⇧⌘N', run: custom },
    { label: t('新建运行配置…', 'New Run Configuration…'), icon: <Plus />, shortcut: '⌘N', run: () => add() },
    { label: t('导入项目…', 'Import Project…'), icon: <FolderInput />, shortcut: '⌘O', run: importProject },
  ]
  function actions(e: MouseEvent, s: Service) {
    const live = running(s, states)
    const busy = states[s.id]?.phase === 'stopping'
    select(s)
    showMenu(
      e,
      [
        {
          label: live ? t('重新运行', 'Rerun') : t('运行', 'Run'),
          icon: live ? <RotateCw className="green" /> : <Play className="green" />,
          shortcut: '⌃R',
          disabled: busy,
          run: () => run([s], live ? 'restart' : 'start'),
        },
        {
          label: busy ? t('强制停止', 'Force Stop') : t('停止', 'Stop'),
          icon: busy ? <OctagonX className="red" /> : <Square className="red" />,
          shortcut: '⌘F2',
          disabled: !live,
          run: () => run([s], 'stop'),
        },
        null,
        ...(s.mode === 'direct'
          ? [
              {
                label: t('重新构建并运行', 'Rebuild and Run'),
                icon: <Hammer />,
                disabled: live,
                run: () => run([s], 'rebuild'),
              },
            ]
          : []),
        {
          label: t('编辑运行配置…', 'Edit Configuration…'),
          icon: <Pencil />,
          disabled: live,
          run: () => edit(s),
        },
        {
          label: t('复制配置…', 'Duplicate Configuration…'),
          icon: <CopyPlus />,
          run: () => edit({ ...s, id: crypto.randomUUID(), name: s.name + t(' 副本', ' copy') }),
        },
        { label: t('在访达中显示', 'Show in Finder'), icon: <FolderOpen />, run: () => reveal(s) },
        null,
        {
          label: t('移除服务…', 'Remove Service…'),
          danger: true,
          icon: <Trash2 />,
          disabled: live,
          run: () => remove([s]),
        },
      ],
      e.type !== 'contextmenu',
    )
  }
  const configMenu: Item[] = [
    ...data.map((s) => ({
      label: s.name,
      icon: <Brand kind={s.kind} />,
      checked: s.id === current?.id,
      run: () => {
        reset()
        select(s)
      },
    })),
    ...(data.length ? [null] : []),
    ...configItems,
  ]
  async function showSpaces(e: MouseEvent) {
    const rect = e.currentTarget.getBoundingClientRect()
    try {
      const spaces = await listSpaces()
      const choices = spaceMenu(
        spaces,
        (prompt) => dialog({ type: 'workspace', spaces, prompt }),
        async (target, mode) => {
          setChanging(true)
          try {
            await changeSpace(space.id, target, mode)
            await refreshSpace()
          } catch (e) {
            notify(String(e))
          } finally {
            setChanging(false)
          }
        },
      )
      popup({
        variant: 'workspaces',
        x: rect.left,
        y: rect.bottom + 3,
        items: [
          ...choices,
          null,
          ...configItems,
          ...(data.length
            ? [null, { label: t('全部服务', 'All Services'), icon: <Layers3 />, run: reset }]
            : []),
          ...Array.from(new Set(data.map((s) => s.cwd))).map((cwd) => ({
            label: homePath(cwd),
            icon: <Folder />,
            run: () => {
              setView('project')
              filter('')
              selectGroup(cwd)
              toggleSide(true)
            },
          })),
        ],
      })
    } catch (e) {
      notify(String(e))
    }
  }
  const toggleConsole = () => {
    toggleBottom(!bottom)
    maximize(false)
  }
  useEffect(() => {
    function keys(e: KeyboardEvent) {
      if (quit || modal || menu || scanning || changing || e.repeat) return
      const k = e.key.toLowerCase()
      if (e.metaKey && e.shiftKey && k === 'n') custom()
      else if (e.metaKey && !e.shiftKey) {
        if (k === 'n') add()
        else if (k === 'o') importProject()
        else if (k === 'f') focusSearch()
        else if (k === ',') dialog({ type: 'settings' })
        else if (k === '8') toggleSide(!side)
        else if (k === '4') toggleConsole()
        else if (k === 'f2' && current) run([current], 'stop')
        else return
      } else if (e.ctrlKey && k === 'r' && current) run([current], active ? 'restart' : 'start')
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  })

  function drag(e: PointerEvent<HTMLDivElement>, isTree: boolean) {
    const el = e.currentTarget
    el.setPointerCapture(e.pointerId)
    const x = e.clientX,
      y = e.clientY
    el.onpointermove = (event) => {
      if (!el.hasPointerCapture(e.pointerId)) return
      if (isTree) {
        store.treeWidth = Math.max(194, Math.min(width + event.clientX - x, innerWidth * 0.36))
        resize(Number(store.treeWidth))
      } else {
        store.consoleHeight = Math.max(120, Math.min(height + y - event.clientY, innerHeight - 255))
        resizeLog(Number(store.consoleHeight))
      }
    }
    el.onlostpointercapture = () => {
      el.onpointermove = null
    }
  }
  const shared = {
    current,
    select,
    menu: actions,
    states,
    run,
    view,
    query,
    scope,
    add: () => add(),
    custom,
    importProject,
  }
  const empty = !data.length
  const consoleShown = !!current && bottom
  return (
    <div className="app">
      <header data-tauri-drag-region>
        <FullscreenControls />
        <button
          className="project-picker"
          title={t('工作空间', 'Workspace') + ' · ' + space.name}
          aria-haspopup="menu"
          aria-expanded={menu?.variant === 'workspaces'}
          disabled={!ready || scanning || changing}
          onClick={showSpaces}
        >
          <img src={mark} alt="" width={28} height={28} />
          <span className="ellipsis">{space.name}</span>
          <ChevronDown size={14} />
        </button>
        <div className="machine row">
          <Laptop size={16} />
          <span className="ellipsis">
            {preferences.showPath && current ? current.cwd : t('本机', 'Local')}
          </span>
        </div>
        <div className="grow" data-tauri-drag-region />
        <button className="run-picker" onClick={(e) => showMenu(e, configMenu, true)}>
          {current ? <Brand kind={current.kind} /> : <SquareTerminal size={16} />}
          <span className="ellipsis">
            {current?.name ||
              (empty ? t('添加运行配置', 'Add Configuration') : t('选择运行配置', 'Select Configuration'))}
          </span>
          <ChevronDown size={14} />
        </button>
        <Tool
          className="green"
          title={active ? t('重新运行  ⌃R', 'Rerun  ⌃R') : t('运行  ⌃R', 'Run  ⌃R')}
          disabled={!current || stopping}
          onClick={() => current && run([current], active ? 'restart' : 'start')}
        >
          {active ? <RotateCw /> : <Play />}
        </Tool>
        <Tool
          className="red"
          title={stopping ? t('强制停止  ⌘F2', 'Force Stop  ⌘F2') : t('停止  ⌘F2', 'Stop  ⌘F2')}
          disabled={!active}
          onClick={() => current && run([current], 'stop')}
        >
          {stopping ? <OctagonX /> : <Square />}
        </Tool>
        <Tool
          title={t('运行选项', 'Run Options')}
          onClick={(e) => (current ? actions(e, current) : showMenu(e, configItems, true))}
        >
          <EllipsisVertical />
        </Tool>
        <div className="divider" />
        <Tool title={t('搜索服务  ⌘F', 'Find Service  ⌘F')} onClick={focusSearch}>
          <Search />
        </Tool>
        <Tool title={t('设置  ⌘,', 'Settings  ⌘,')} onClick={() => dialog({ type: 'settings' })}>
          <Gear />
        </Tool>
      </header>
      <div className="workspace">
        <nav>
          <Tool
            title={t('服务  ⌘8', 'Services  ⌘8')}
            aria-pressed={side && view === 'type'}
            onClick={() => switchView('type')}
          >
            <Layers3 />
          </Tool>
          <Tool
            title={t('按项目分组', 'Group by Project')}
            aria-pressed={side && view === 'project'}
            onClick={() => switchView('project')}
          >
            <Folder />
          </Tool>
          <Tool
            title={t('运行中的服务', 'Running Services')}
            aria-pressed={side && view === 'running'}
            onClick={() => switchView('running')}
          >
            <CirclePlay />
            {!!runningCount && <i />}
          </Tool>
          <div className="grow" />
          <Tool
            title={t('控制台  ⌘4', 'Console  ⌘4')}
            disabled={!current}
            aria-pressed={consoleShown}
            onClick={toggleConsole}
          >
            <SquareTerminal />
          </Tool>
        </nav>
        {side && (
          <>
            <aside className="island" style={{ width }}>
              <Tree
                {...shared}
                rows={filtered}
                filter={filter}
                selectGroup={selectGroup}
                showMenu={showMenu}
              />
            </aside>
            <div
              className="sash vertical"
              onDoubleClick={() => {
                store.treeWidth = 292
                resize(292)
              }}
              onPointerDown={(e) => drag(e, true)}
            />
          </>
        )}
        <main>
          {empty ? (
            <section className="island grow">{ready && <Welcome {...shared} sample={sample} />}</section>
          ) : (
            <>
              {!(max && consoleShown) && (
                <section className="island grow overview">
                  <Services {...shared} rows={rows} reset={reset} reveal={reveal} />
                </section>
              )}
              {current && bottom && (
                <>
                  {!max && (
                    <div
                      className="sash"
                      onDoubleClick={() => {
                        store.consoleHeight = 292
                        resizeLog(292)
                      }}
                      onPointerDown={(e) => drag(e, false)}
                    />
                  )}
                  <section
                    className={'island console ' + (max ? 'max' : '')}
                    style={{ height: max ? '100%' : height }}
                  >
                    <Console
                      key={current.id}
                      workspaceId={space.id}
                      locale={loc}
                      language={language}
                      s={current}
                      status={states[current.id]}
                      edit={() => edit(current)}
                      hide={toggleConsole}
                      max={max}
                      maximize={() => maximize(!max)}
                      notify={notify}
                    />
                  </section>
                </>
              )}
            </>
          )}
        </main>
      </div>
      <div className="statusbar">
        <Monitor size={14} />
        {t('本地服务', 'Local Services')}
        {current && (
          <>
            <ChevronRight size={13} />
            <button className="status-folder" onClick={() => reveal(current)} title={current.cwd}>
              <Folder size={14} />
              {base(current.cwd)}
            </button>
            <ChevronRight size={13} />
            <Brand kind={current.kind} size={14} />
            <span className="ellipsis">{current.name}</span>
          </>
        )}
        <div className="grow" data-tauri-drag-region />
        {scanning && <span>{t('正在识别运行配置…', 'Scanning configurations…')}</span>}
        {current && isSample(current) && <span className="sample-label">{t('示例项目', 'Samples')}</span>}
        <button
          onClick={() => {
            filter('')
            selectGroup('')
            setView('running')
            toggleSide(true)
          }}
        >
          <i className={runningCount ? 'online' : ''} />
          {runningCount} {t('个运行中', 'running')}
        </button>
        <button onClick={reset}>
          {t('共', 'Total')} {data.length} {t('个服务', data.length === 1 ? 'service' : 'services')}
        </button>
        <div className="divider" />
        <span className="encoding">UTF-8</span>
        {preferences.metrics && (
          <>
            <div className="divider" />
            <div
              className="totals"
              title={t(
                '所有活动服务及其子进程的 CPU 和常驻内存总和',
                'Total CPU usage and resident memory of all active services and their children',
              )}
            >
              {t('总计', 'Total')}
              <Cpu size={14} />
              CPU {format(totals.cpu)}%
              <MemoryStick size={15} />
              {t('内存', 'Memory')} {memory}
            </div>
          </>
        )}
      </div>
      {menu && <Menu menu={menu} close={closeMenu} />}
      {modal?.type === 'edit' && (
        <Config
          initial={modal.value}
          editing={data.some((s) => s.id === modal.value.id)}
          close={close}
          commit={commit}
        />
      )}
      {modal?.type === 'import' && (
        <Importer
          scan={modal.scan}
          cwd={modal.cwd}
          existing={data}
          close={close}
          commit={commit}
          manual={() => add(modal.cwd)}
        />
      )}
      {modal?.type === 'workspace' && (
        <WorkspaceDialog {...modal} count={data.length} close={close} refresh={refreshSpace} />
      )}
      {modal?.type === 'subscription' && <Subscription startup={false} close={close} lock={lock} />}
      {modal?.type === 'settings' && (
        <Settings
          close={close}
          preferences={preferences}
          apply={(p) => {
            store.appearance = JSON.stringify(p)
            document.documentElement.lang = locale(p)
            setPreferences(p)
          }}
          hasSample={!!samples.length}
          removeSample={() => remove(samples)}
          sample={sample}
        />
      )}
      {modal?.type === 'remove' && (
        <Dialog
          title={t('移除服务', 'Remove Service')}
          small
          close={close}
          footer={
            <>
              <button className="btn" onClick={close}>
                {t('取消', 'Cancel')}
              </button>
              <button
                className="btn danger"
                onClick={async () => {
                  try {
                    await persist(data.filter((s) => !modal.items.includes(s)))
                    close()
                    reset()
                    await refresh()
                  } catch (e) {
                    close()
                    notify(String(e))
                  }
                }}
              >
                {t('移除', 'Remove')}
              </button>
            </>
          }
        >
          <div className="confirm">
            {t('确定移除', 'Remove ')}
            {modal.items.length === 1
              ? '“' + modal.items[0].name + '”'
              : t('这 ', 'these ') + modal.items.length + t(' 个示例服务', ' sample services')}
            {t('的运行配置？', '?')}
            <p>{t('项目文件会保留在原目录。', 'Project files will be kept.')}</p>
          </div>
        </Dialog>
      )}
      {quit && (
        <Dialog
          title={t('退出 Code Launcher', 'Quit Code Launcher')}
          small
          close={cancelQuit}
          footer={
            <>
              <button className="btn" disabled={quit === 'exiting'} onClick={cancelQuit}>
                {t('取消', 'Cancel')}
              </button>
              <button
                className="btn danger"
                disabled={quit === 'exiting'}
                onClick={async () => {
                  setQuit('exiting')
                  try {
                    await request('confirm_quit')
                  } catch (e) {
                    setQuit(undefined)
                    notify(String(e))
                  }
                }}
              >
                {quit === 'exiting' ? t('正在停止…', 'Stopping…') : t('停止并退出', 'Stop and Quit')}
              </button>
            </>
          }
        >
          <div className="confirm">
            {t(
              '退出会停止所有工作空间中正在运行的服务。',
              'Quitting stops running services in all workspaces.',
            )}
            <p>{quitSpaces.join('、')}</p>
          </div>
        </Dialog>
      )}
      {notice && (
        <div role="status" className="toast">
          {notice}
          <Tool title={t('关闭通知', 'Dismiss')} onClick={() => showNotice('')}>
            <X />
          </Tool>
        </div>
      )}
    </div>
  )
}
