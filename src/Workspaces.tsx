import { useEffect, useRef, useState } from 'react'
import { CircleHelp, Layers3, Pencil, Plus, RotateCcw, Trash2, TriangleAlert } from 'lucide-react'
import { t } from './locale'
import { request } from './model'
import { readRoots } from './orcaScan'
import type { Item } from './ui'
import './workspaces.css'

export type Space = {
  home: string
  id: string
  name: string
  current: boolean
  open: boolean
  services: number | null
  running: number
  hasRunning: boolean
}
type Target = { type: 'open'; id: string; name: string }
export type SpacePrompt = Target | { type: 'create' | 'rename' | 'delete' }
type Change = Target | { type: 'create' | 'rename'; name: string } | { type: 'delete' }
type Mode = 'new' | 'current'
export const selectionKey = (id: string) => (id === 'default' ? 'activeId' : 'activeId.' + id)
export const orcaKey = (id: string) => 'orcaRoot.' + id
export function listSpaces() {
  const prefix = orcaKey('')
  const orcaRoots = Object.fromEntries(
    Object.keys(localStorage)
      .filter((key) => key.startsWith(prefix))
      .map((key) => [key.slice(prefix.length), readRoots(localStorage.getItem(key))]),
  )
  return request<Space[]>('workspace_list', { orcaRoots })
}
export const preferredMode = (): Mode | null => {
  const mode = localStorage.workspaceOpenMode
  return mode === 'new' || mode === 'current' ? mode : null
}

const colors = ['#4274d8', '#258567', '#8855cc', '#b8458e', '#377e98', '#ac622c', '#5262c8', '#787f30']
const graphemes = new Intl.Segmenter(undefined, { granularity: 'grapheme' })

function initials(name: string) {
  const chars = (value: string) => Array.from(graphemes.segment(value), (part) => part.segment)
  const words: string[] = name.match(/[\p{L}\p{M}\p{N}]+/gu) ?? []
  if (words.length > 1) return (chars(words[0])[0] + chars(words.at(-1)!)[0]).toUpperCase()
  const letters = chars(words[0] ?? name)
  const capitals = letters.filter((letter) => /\p{Lu}/u.test(letter))
  return (capitals.length > 1 ? capitals : letters).slice(0, 2).join('').toUpperCase()
}

function SpaceBadge({ space }: { space: Space }) {
  const index =
    space.id === 'default' ? 0 : 1 + ((parseInt(space.id.slice(0, 8), 16) || 0) % (colors.length - 1))
  return (
    <span className="space-badge" aria-hidden="true" style={{ backgroundColor: colors[index] }}>
      {initials(space.name)}
    </span>
  )
}

function SpaceDetails({ services, running }: Space) {
  if (services == null) return t('无法读取服务列表', 'Service list unavailable')
  if (!services) return t('暂无服务', 'No services')
  return (
    <>
      {services + t(' 个服务', services === 1 ? ' service' : ' services')}
      {' · '}
      <span className={running ? 'green' : undefined}>{running + t(' 个运行中', ' running')}</span>
    </>
  )
}

export function spaceMenu(
  spaces: Space[],
  show: (prompt: SpacePrompt) => void,
  focus: (target: Target, mode: Mode) => void,
): Item[] {
  const mode = preferredMode()
  const row = (space: Space): Item => ({
    label: space.name,
    icon: <SpaceBadge space={space} />,
    description: <SpaceDetails {...space} />,
    checked: space.current,
    run: () => {
      if (space.current) return
      const target: Target = { type: 'open', id: space.id, name: space.name }
      if (space.open || mode) focus(target, mode ?? 'current')
      else show(target)
    },
  })
  const others = spaces.filter((space) => !space.open)
  const items: Item[] = [
    { heading: t('已打开的工作空间', 'Open Workspaces') },
    ...spaces.filter((space) => space.current).map(row),
    ...spaces.filter((space) => space.open && !space.current).map(row),
  ]
  if (others.length) items.push(null, { heading: t('其他工作空间', 'Other Workspaces') }, ...others.map(row))
  items.push(
    null,
    { label: t('新建工作空间…', 'New Workspace…'), icon: <Plus />, run: () => show({ type: 'create' }) },
    {
      label: t('重命名工作空间…', 'Rename Workspace…'),
      icon: <Pencil />,
      run: () => show({ type: 'rename' }),
    },
    {
      label: t('删除工作空间…', 'Delete Workspace…'),
      icon: <Trash2 />,
      danger: true,
      disabled: spaces.length < 2,
      run: () => show({ type: 'delete' }),
    },
  )
  if (mode)
    items.push({
      label: t('切换时重新询问', 'Ask Before Switching Again'),
      icon: <RotateCcw />,
      run: () => localStorage.removeItem('workspaceOpenMode'),
    })
  return items
}

export async function changeSpace(workspaceId: string, action: Change, mode: Mode = 'current') {
  await request('change_workspace', { workspaceId, action, newWindow: mode === 'new' })
  if (action.type === 'delete') {
    localStorage.removeItem(selectionKey(workspaceId))
    localStorage.removeItem(orcaKey(workspaceId))
  }
}

export function WorkspaceDialog({
  spaces,
  prompt,
  count,
  close,
  refresh,
}: {
  spaces: Space[]
  prompt: SpacePrompt
  count: number
  close: () => void
  refresh: () => Promise<void>
}) {
  const current = spaces.find((s) => s.current)!
  const [name, setName] = useState(prompt.type === 'rename' ? current.name : '')
  const [target, setTarget] = useState<Target | { type: 'create'; name: string } | undefined>(
    prompt.type === 'open' ? prompt : undefined,
  )
  const [remember, setRemember] = useState(false)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const ref = useRef<HTMLDialogElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const removing = prompt.type === 'delete'
  const creating = prompt.type === 'create'
  const title = target
    ? t('打开工作空间', 'Open Workspace')
    : removing
      ? t('删除工作空间', 'Delete Workspace')
      : creating
        ? t('新建工作空间', 'New Workspace')
        : t('重命名工作空间', 'Rename Workspace')

  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  useEffect(() => {
    if (target) ref.current?.querySelector<HTMLButtonElement>('.primary')?.focus()
    else input.current?.select()
  }, [target])

  async function apply(action: Change, mode: Mode = 'current') {
    if (busy) return
    setBusy(true)
    setError('')
    try {
      await changeSpace(current.id, action, mode)
      if (remember) localStorage.workspaceOpenMode = mode
      await refresh()
      close()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }
  function submit() {
    if (busy) return
    if (target) return void apply(target)
    if (removing) return void apply({ type: 'delete' })
    const next = name.trim()
    if (!next) return
    if (spaces.some((s) => (creating || !s.current) && s.name.toLowerCase() === next.toLowerCase())) {
      setError(t('工作空间名称已存在，请换一个名称。', 'A workspace with that name already exists.'))
      return
    }
    if (!creating) return void apply({ type: 'rename', name: next })
    const mode = preferredMode()
    if (mode) void apply({ type: 'create', name: next }, mode)
    else setTarget({ type: 'create', name: next })
  }
  const Icon = target ? CircleHelp : removing ? TriangleAlert : Layers3
  return (
    <dialog
      ref={ref}
      className="workspace-dialog"
      aria-labelledby="workspace-title"
      onCancel={(e) => {
        e.preventDefault()
        if (!busy) close()
      }}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault()
          submit()
        }}
      >
        <Icon size={26} className={target ? 'workspace-question' : removing ? 'red' : 'workspace-icon'} />
        <div>
          <h2 id="workspace-title">{title}</h2>
          {target ? (
            <>
              <p>
                {t('可以在新窗口打开', 'You can open ')}
                <strong>“{target.name}”</strong>
                {t('，也可以在当前窗口切换。', ' in a new window or replace the workspace in this window.')}
              </p>
              <p>{t('你希望如何打开该工作空间？', 'How would you like to open the workspace?')}</p>
              <label className="row">
                <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
                {t('不再询问', "Don't ask again")}
              </label>
            </>
          ) : removing ? (
            <>
              <p>
                {t('确定删除工作空间', 'Delete workspace ')}
                <strong>“{current.name}”</strong>
                {t('吗？', '?')}
              </p>
              <p>
                {t('将移除该空间的全部 ', 'This removes all ')}
                {count}
                {t(
                  ' 个服务配置（含 Worktree）和日志，无法撤销。项目文件和全局设置会保留。',
                  ' service configurations (including Worktree) and their logs. This cannot be undone. Project files and global settings are kept.',
                )}
              </p>
              {current.hasRunning && (
                <p className="red">
                  {t('请先停止该工作空间的所有服务。', 'Stop all services in this workspace first.')}
                </p>
              )}
            </>
          ) : (
            <>
              <label>
                {t('工作空间名称', 'Workspace name')}
                <input
                  ref={input}
                  type="text"
                  maxLength={64}
                  value={name}
                  autoComplete="off"
                  spellCheck={false}
                  placeholder={t('例如：开发环境', 'e.g. Development')}
                  onChange={(e) => {
                    setName(e.target.value)
                    setError('')
                  }}
                />
              </label>
              {creating && (
                <p className="muted">
                  {t(
                    '新空间有独立的服务列表，沿用全局 SDK 和界面设置。',
                    'Start with an empty service list and keep your shared SDK and appearance settings.',
                  )}
                </p>
              )}
            </>
          )}
          {error && (
            <p className="red" role="alert">
              {error}
            </p>
          )}
          <div className="workspace-buttons">
            <button className="btn" disabled={busy} type="button" onClick={close}>
              {t('取消', 'Cancel')}
            </button>
            {target && (
              <button className="btn" disabled={busy} type="button" onClick={() => apply(target, 'new')}>
                {t('新窗口', 'New Window')}
              </button>
            )}
            <button
              className={'btn ' + (removing ? 'danger' : 'primary')}
              type="submit"
              disabled={
                busy ||
                (removing
                  ? current.hasRunning
                  : !target && (!name.trim() || (!creating && name.trim() === current.name)))
              }
            >
              {target
                ? t('当前窗口', 'This Window')
                : removing
                  ? t('删除', 'Delete')
                  : creating
                    ? t('创建', 'Create')
                    : t('重命名', 'Rename')}
            </button>
          </div>
        </div>
      </form>
    </dialog>
  )
}
