import { t } from './locale'
import { useState, type MouseEvent } from 'react'
import {
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Ellipsis,
  EllipsisVertical,
  ExternalLink,
  Folder,
  FolderInput,
  ListTree,
  OctagonX,
  Pencil,
  Play,
  Plus,
  RotateCw,
  Search,
  Square,
  SquareTerminal,
  X,
} from 'lucide-react'
import {
  base,
  duration,
  homePath,
  kinds,
  label,
  types,
  type Action,
  type Service,
  type States,
} from './model'
import { Brand, SearchBox, StatusDot, Tool, type ShowMenu } from './ui'
import mark from './mark.svg'

type Props = {
  rows: Service[]
  states: States
  current?: Service
  select: (s: Service) => void
  run: (s: Service[], action: Action) => void
  menu: (e: MouseEvent, s: Service) => void
}
export type Add = { custom: () => void; add: () => void; importProject: () => void }
export type View = 'type' | 'project' | 'orca' | 'running'

export function Tree({
  rows,
  states,
  current,
  select,
  run,
  menu,
  view,
  scope,
  selectGroup,
  query,
  filter,
  add,
  importProject,
  showMenu,
}: Props &
  Add & {
    view: View
    scope: string
    selectGroup: (key: string) => void
    query: string
    filter: (value: string) => void
    showMenu: ShowMenu
  }) {
  const [closed, collapse] = useState<string[]>([])
  const selectedGroup = current ? null : scope
  const project = view === 'project'
  const groups = (project ? [...new Set(rows.map((s) => s.cwd))] : kinds)
    .map((key) => ({
      key,
      items: rows.filter((s) => (project ? s.cwd : s.kind) === key),
    }))
    .filter((g) => g.items.length)
  const allClosed = groups.length > 0 && groups.every((g) => closed.includes(g.key))
  const toggle = (key: string) =>
    collapse(closed.includes(key) ? closed.filter((k) => k !== key) : [...closed, key])
  return (
    <>
      <div className="panel-head tree-head">
        <strong className="grow">
          {project
            ? t('项目', 'Projects')
            : view === 'running'
              ? t('运行中', 'Running')
              : t('服务', 'Services')}
        </strong>
        <Tool title={t('新建运行配置  ⌘N', 'New Configuration  ⌘N')} onClick={add}>
          <Plus />
        </Tool>
        <Tool title={t('导入项目  ⌘O', 'Import Project  ⌘O')} onClick={importProject}>
          <FolderInput />
        </Tool>
        <div className="divider" />
        <Tool
          title={allClosed ? t('展开全部', 'Expand All') : t('折叠全部', 'Collapse All')}
          disabled={!groups.length}
          onClick={() => collapse(allClosed ? [] : groups.map((g) => g.key))}
        >
          {allClosed ? <ChevronsUpDown /> : <ChevronsDownUp />}
        </Tool>
      </div>
      <div className="tree-search">
        <SearchBox query={query} set={filter} placeholder={t('搜索服务或端口', 'Search services or ports')} />
      </div>
      <div className="tree-list">
        <button
          className={'list-row root-row' + (selectedGroup === '' ? ' selected' : '')}
          aria-current={selectedGroup === ''}
          onClick={() => selectGroup('')}
        >
          <ListTree size={16} />
          {view === 'running' ? t('所有运行中的服务', 'All Running Services') : t('全部服务', 'All Services')}
          <span className="grow" />
          <small>{rows.length}</small>
        </button>
        {groups.map(({ key, items }) => {
          const first = items[0]
          const text = project ? base(key) : types[first.kind]
          const open = !!query || !closed.includes(key)
          const actions = (e: MouseEvent) =>
            showMenu(
              e,
              [
                {
                  label: t('运行分组', 'Run Group'),
                  icon: <Play className="green" />,
                  disabled: items.every((s) => states[s.id]?.active),
                  run: () => run(items, 'start'),
                },
                {
                  label: t('重启分组', 'Restart Group'),
                  icon: <RotateCw />,
                  run: () => run(items, 'restart'),
                },
                {
                  label: t('停止分组', 'Stop Group'),
                  icon: <Square className="red" />,
                  disabled: !items.some((s) => states[s.id]?.active),
                  run: () => run(items, 'stop'),
                },
              ],
              e.type !== 'contextmenu',
            )
          return (
            <div key={key} className="group">
              <div
                className={'list-row group-head' + (selectedGroup === key ? ' selected' : '')}
                aria-current={selectedGroup === key}
                title={key}
                onClick={() => selectGroup(key)}
                onContextMenu={actions}
              >
                <button
                  className="triangle"
                  aria-label={open ? t('折叠分组', 'Collapse Group') : t('展开分组', 'Expand Group')}
                  onClick={(e) => {
                    e.stopPropagation()
                    toggle(key)
                  }}
                >
                  {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                </button>
                {project ? <Folder size={16} className="muted" /> : <Brand kind={first.kind} />}
                <span className="grow ellipsis">{text}</span>
                <small>{items.length}</small>
                <Tool
                  title={t('分组操作', 'Group Actions')}
                  onClick={(e) => {
                    e.stopPropagation()
                    actions(e)
                  }}
                >
                  <Ellipsis />
                </Tool>
              </div>
              {open &&
                items.map((s) => (
                  <button
                    key={s.id}
                    className={'list-row tree-leaf ' + (current?.id === s.id ? 'selected' : '')}
                    aria-current={current?.id === s.id}
                    title={s.name + '\n' + s.cwd}
                    onClick={() => select(s)}
                    onContextMenu={(e) => menu(e, s)}
                  >
                    <Brand kind={s.kind} size={15} />
                    <span className="grow tree-label">
                      <span>{s.name}</span>
                      {states[s.id]?.ports.map((port) => (
                        <span key={port} className="tree-port" title={'TCP ' + port}>
                          :{port}
                        </span>
                      ))}
                      {states[s.id]?.udp.map((port) => (
                        <span key={'udp' + port} className="tree-port udp" title={'UDP ' + port}>
                          :{port}/udp
                        </span>
                      ))}
                    </span>
                    <StatusDot status={states[s.id]} />
                  </button>
                ))}
            </div>
          )
        })}
        {!groups.length && (
          <div className="tree-empty">
            {query
              ? t('没有匹配的服务', 'No matching services')
              : view === 'running'
                ? t('暂无运行中的服务', 'No running services')
                : t('暂无服务', 'No services')}
          </div>
        )}
      </div>
    </>
  )
}

export function Services({
  rows,
  detected,
  replaced,
  edit,
  current,
  states,
  select,
  menu,
  run,
  scope,
  reset,
  view,
  add,
  importProject,
  custom,
  reveal,
  query,
}: Props &
  Add & {
    detected: ReadonlyMap<string, { source: string; inherited: boolean }>
    replaced: ReadonlySet<string>
    edit: (s: Service) => void
    scope: string
    reset: () => void
    view: View
    reveal: (s: Service, p: number) => void
    query: string
  }) {
  const [checked, setChecked] = useState<string[]>([])
  const selected = rows.filter((s) => checked.includes(s.id))
  const targets = selected.length ? selected : rows
  const all = !!rows.length && selected.length === rows.length
  const hasStopped = targets.some((s) => !states[s.id]?.active),
    hasRunning = targets.some((s) => states[s.id]?.active)
  const title = scope
    ? view === 'project' || view === 'orca'
      ? base(scope)
      : types[rows[0]?.kind] || scope
    : view === 'running'
      ? t('运行中', 'Running')
      : view === 'orca'
        ? t('已保存的 Orca 服务', 'Saved Orca Services')
        : t('全部服务', 'All Services')
  return (
    <>
      <div className="panel-head list-head">
        <strong className="ellipsis">
          {selected.length ? t('已选 ', 'Selected ') + selected.length + t(' 项', ' items') : title}
        </strong>
        {!selected.length && <small>{rows.length}</small>}
        {(scope || selected.length > 0) && (
          <Tool
            title={t('清除选择', 'Clear Selection')}
            onClick={() => (selected.length ? setChecked([]) : reset())}
          >
            <X />
          </Tool>
        )}
        <div className="divider" />
        <button className="ghost" disabled={!hasStopped} onClick={() => run(targets, 'start')}>
          <Play className="green" />
          {selected.length ? t('运行所选', 'Run Selected') : t('全部运行', 'Run All')}
        </button>
        <button className="ghost" disabled={!hasRunning} onClick={() => run(targets, 'stop')}>
          <Square className="red" />
          {selected.length ? t('停止所选', 'Stop Selected') : t('全部停止', 'Stop All')}
        </button>
        {selected.length > 0 && (
          <Tool title={t('重启所选', 'Restart Selected')} onClick={() => run(targets, 'restart')}>
            <RotateCw />
          </Tool>
        )}
        <div className="grow" />
        <button
          className="ghost extra"
          title={t('自定义启动  ⇧⌘N', 'Custom Command  ⇧⌘N')}
          aria-label={t('自定义启动', 'Custom Command')}
          onClick={custom}
        >
          <SquareTerminal />
          {t('自定义启动', 'Custom Command')}
        </button>
        <button
          className="ghost extra"
          title={t('导入项目  ⌘O', 'Import Project  ⌘O')}
          aria-label={t('导入项目', 'Import Project')}
          onClick={importProject}
        >
          <FolderInput />
          {t('导入项目', 'Import Project')}
        </button>
        <button className="btn primary" onClick={add}>
          <Plus />
          {t('新建服务', 'New Service')}
        </button>
      </div>
      <div className="service-scroll">
        <div className="service-row table-head">
          <input
            aria-label={t('全选服务', 'Select all services')}
            type="checkbox"
            ref={(el) => {
              if (el) el.indeterminate = !!selected.length && !all
            }}
            checked={all}
            onChange={() => setChecked(all ? [] : rows.map((s) => s.id))}
            disabled={!rows.length}
          />
          <span>{t('服务名称', 'Service name')}</span>
          <span className="type-column">{t('类型', 'Type')}</span>
          <span>{t('状态', 'Status')}</span>
          <span>{t('端口', 'Port')}</span>
          <span className="pid-column">PID</span>
          <span className="time-column">{t('运行时长', 'Uptime')}</span>
          <span className="last">{t('操作', 'Actions')}</span>
        </div>
        {rows.map((s) => {
          const st = states[s.id],
            active = !!st?.active
          const auto = detected.get(s.id)
          const source = replaced.has(s.id)
            ? t('旧工作树', 'Previous worktree')
            : auto && (auto.inherited ? t('原仓库', 'Original') : t('自动识别', 'Detected'))
          const hint = auto
            ? source + ' · ' + auto.source + '\n' + t('首次运行时保存配置', 'Saved on first run')
            : source
          return (
            <div
              key={s.id}
              tabIndex={0}
              className={'service-row service ' + (s.id === current?.id ? 'active' : '')}
              onClick={() => select(s)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && e.currentTarget === e.target) select(s)
              }}
              onContextMenu={(e) => menu(e, s)}
            >
              <input
                type="checkbox"
                aria-label={t('选择 ', 'Choose ') + s.name}
                checked={checked.includes(s.id)}
                onClick={(e) => e.stopPropagation()}
                onChange={(e) =>
                  setChecked(e.target.checked ? [...checked, s.id] : checked.filter((id) => id !== s.id))
                }
              />
              <div
                className="row service-name"
                title={[s.name, homePath(s.cwd), hint].filter(Boolean).join('\n')}
              >
                <Brand kind={s.kind} size={17} />
                <span className="ellipsis">{s.name}</span>
                {source && (
                  <small className="orca-source" title={hint}>
                    {source}
                  </small>
                )}
              </div>
              <span className="type-column ellipsis">{label(s)}</span>
              <StatusDot status={st} full />
              <div className="ports">
                {st?.ports.map((port) => (
                  <button
                    key={port}
                    className="port"
                    onClick={(e) => {
                      e.stopPropagation()
                      reveal(s, port)
                    }}
                    title={t('打开 http://127.0.0.1:', 'Open http://127.0.0.1:') + port}
                  >
                    {port}
                    <ExternalLink size={11} />
                  </button>
                ))}
                {st?.udp.map((port) => (
                  <span className="udp" key={'udp' + port} title={'UDP ' + port}>
                    {port}/udp
                  </span>
                ))}
                {!st?.ports.length && !st?.udp.length && <span className="faint">—</span>}
              </div>
              <span className="pid-column numeric">{st?.pid || '—'}</span>
              <span className="time-column numeric">
                {st?.started ? duration(st.started, st.ended || Date.now()) : '—'}
              </span>
              <div className="row operations" onClick={(e) => e.stopPropagation()}>
                {active ? (
                  <Tool
                    className="green"
                    title={t('重启', 'Restart')}
                    disabled={st?.phase === 'stopping'}
                    onClick={() => run([s], 'restart')}
                  >
                    <RotateCw />
                  </Tool>
                ) : (
                  <Tool
                    className="green"
                    title={auto ? t('保存并运行', 'Save and Run') : t('运行', 'Run')}
                    onClick={() => run([s], 'start')}
                  >
                    <Play />
                  </Tool>
                )}
                {auto ? (
                  <Tool title={t('编辑运行配置…', 'Edit Configuration…')} onClick={() => edit(s)}>
                    <Pencil />
                  </Tool>
                ) : (
                  <Tool
                    title={st?.phase === 'stopping' ? t('强制停止', 'Force Stop') : t('停止', 'Stop')}
                    className="red"
                    disabled={!active}
                    onClick={() => run([s], 'stop')}
                  >
                    {st?.phase === 'stopping' ? <OctagonX /> : <Square />}
                  </Tool>
                )}
                <Tool title={t('更多操作', 'More Actions')} onClick={(e) => menu(e, s)}>
                  <EllipsisVertical />
                </Tool>
              </div>
            </div>
          )
        })}
        {!rows.length && (
          <div className="center-message">
            <Search size={24} />
            {query
              ? t('没有匹配的服务', 'No matching services')
              : t('暂无运行中的服务', 'No running services')}
            <button className="link" onClick={reset}>
              {t('查看全部服务', 'Show All Services')}
            </button>
          </div>
        )}
      </div>
    </>
  )
}

export function Welcome({ sample, ...actions }: { sample: () => void } & Add) {
  return (
    <div className="welcome">
      <div className="diagram" aria-hidden="true">
        <svg width="336" height="114" viewBox="0 0 336 114" fill="none">
          <path
            d="M38 23H89Q98 23 98 32V48Q98 57 107 57H229Q238 57 238 48V32Q238 23 247 23H298M38 91H89Q98 91 98 82V66Q98 57 107 57M298 91H247Q238 91 238 82V66Q238 57 229 57"
            stroke="currentColor"
            strokeWidth="1.5"
          />
          {[73, 263].map((x) => (
            <g key={x}>
              <circle cx={x} cy="23" r="3" fill="currentColor" />
              <circle cx={x} cy="91" r="3" fill="currentColor" />
            </g>
          ))}
        </svg>
        <img src={mark} width={80} height={80} alt="" />
        {(['spring', 'npm', 'go', 'python'] as const).map((k) => (
          <span key={k}>
            <Brand kind={k} size={21} />
          </span>
        ))}
      </div>
      <h1>Code Launcher</h1>
      <p>{t('导入项目，集中启动和管理本地服务', 'Import projects to run and manage local services')}</p>
      <NewServiceActions {...actions} />
      <button className="link" onClick={sample}>
        {t('载入示例服务', 'Load Sample Services')}
        <ChevronRight size={14} />
      </button>
    </div>
  )
}

export function NewServiceActions({ add, importProject, custom, project }: Add & { project?: boolean }) {
  return (
    <div className="row">
      <button className="btn primary" onClick={importProject}>
        <FolderInput />
        {project ? t('导入运行配置', 'Import Configurations') : t('导入项目', 'Import Project')}
        <kbd>⌘O</kbd>
      </button>
      <button className="btn" onClick={add}>
        <Plus />
        {t('新建服务', 'New Service')}
        <kbd>⌘N</kbd>
      </button>
      <button className="btn" onClick={custom}>
        <SquareTerminal />
        {t('自定义启动', 'Custom Command')}
      </button>
    </div>
  )
}
