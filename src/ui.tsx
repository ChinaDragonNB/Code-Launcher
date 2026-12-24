import { t } from './locale'
import {
  useEffect,
  useLayoutEffect,
  useRef,
  type ReactNode,
  type MouseEvent,
  type ButtonHTMLAttributes,
} from 'react'
import { Check, SquareTerminal, X } from 'lucide-react'
import {
  siApachemaven,
  siGo,
  siGradle,
  siNpm,
  siNodedotjs,
  siOpenjdk,
  siPython,
  siRust,
  siSpring,
} from 'simple-icons'
import { phases, type Kind, type Status } from './model'

const brands = {
  spring: [siSpring, '#62ac35'],
  npm: [siNpm, '#d34646'],
  node: [siNodedotjs, '#509844'],
  go: [siGo, '#00a9cc'],
  python: [siPython, '#4386ba'],
  maven: [siApachemaven, '#c34f77'],
  gradle: [siGradle, '#459491'],
  java: [siOpenjdk, '#e37d3f'],
  jar: [siOpenjdk, '#e37d3f'],
  cargo: [siRust, 'currentColor'],
} as const

export function Brand({ kind, size = 16 }: { kind: Kind; size?: number }) {
  if (kind === 'shell') return <SquareTerminal size={size} className="muted" />
  const [icon, fill] = brands[kind]
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      {kind === 'npm' && <path fill="white" d="M1 8H23V16H1Z" />}
      <path d={icon.path} fill={fill} />
      {kind === 'python' && (
        <path
          d={icon.path}
          fill="#efb840"
          clipPath="polygon(100% 0,100% 100%,0 100%,0 82%,43% 50%,70% 50%,76% 23%)"
        />
      )}
    </svg>
  )
}
export function StatusDot({ status, full = false }: { status?: Status; full?: boolean }) {
  const phase = status?.phase ?? 'stopped'
  const [zh, en] = phases[phase]
  const name = t(zh, en)
  return (
    <span className={'state ' + phase} title={name}>
      <i />
      {full && name}
    </span>
  )
}
export function Tool({
  title,
  children,
  className = '',
  ...other
}: ButtonHTMLAttributes<HTMLButtonElement> & { title: string }) {
  return (
    <button type="button" {...other} className={'tool ' + className} title={title} aria-label={title}>
      {children}
    </button>
  )
}
export type Item =
  | {
      label: string
      description?: ReactNode
      icon?: ReactNode
      run: () => void
      checked?: boolean
      shortcut?: string
      disabled?: boolean
      danger?: boolean
    }
  | { heading: string }
  | null
export type Popup = { x: number; y: number; items: Item[]; right?: boolean; variant?: 'workspaces' }
export type ShowMenu = (e: MouseEvent, items: Item[], right?: boolean) => void
export function Menu({ menu, close }: { menu: Popup; close: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = ref.current!
    el.style.left =
      Math.max(6, Math.min(menu.x - (menu.right ? el.offsetWidth : 0), innerWidth - el.offsetWidth - 6)) +
      'px'
    el.style.top = Math.max(6, Math.min(menu.y, innerHeight - el.offsetHeight - 6)) + 'px'
    el.focus()
    function outside(e: PointerEvent) {
      if (!el.contains(e.target as Node)) close()
    }
    document.addEventListener('pointerdown', outside)
    window.addEventListener('blur', close)
    return () => {
      document.removeEventListener('pointerdown', outside)
      window.removeEventListener('blur', close)
    }
  }, [menu, close])
  return (
    <div
      className={menu.variant === 'workspaces' ? 'popup workspace-menu' : 'popup'}
      role="menu"
      tabIndex={-1}
      ref={ref}
      onKeyDown={(e) => {
        if (e.key === 'Escape') close()
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault()
          const all = Array.from(ref.current!.querySelectorAll<HTMLButtonElement>('button:enabled'))
          const i = all.indexOf(document.activeElement as HTMLButtonElement)
          all[(i + (e.key === 'ArrowUp' ? -1 : 1) + all.length) % all.length]?.focus()
        }
      }}
    >
      {menu.items.map((item, i) => {
        if (!item) return <hr key={i} />
        if ('heading' in item)
          return (
            <div className="menu-heading" key={i}>
              {item.heading}
            </div>
          )
        return (
          <button
            key={i}
            role="menuitem"
            disabled={item.disabled}
            className={item.description ? 'menu-detail' : item.danger ? 'red' : ''}
            aria-current={item.description && item.checked ? true : undefined}
            title={item.description ? item.label : undefined}
            onClick={() => {
              close()
              item.run()
            }}
          >
            {item.description ? (
              <>
                {item.icon}
                <span className="grow">
                  <span className="ellipsis">{item.label}</span>
                  <span className="ellipsis muted">{item.description}</span>
                </span>
                {item.checked && <Check size={17} />}
              </>
            ) : (
              <>
                <span className="menu-icon">{item.checked ? <Check size={15} /> : item.icon}</span>
                <span className="ellipsis">{item.label}</span>
                <kbd>{item.shortcut}</kbd>
              </>
            )}
          </button>
        )
      })}
    </div>
  )
}

export function Dialog({
  title,
  close,
  children,
  footer,
  small = false,
  className = '',
}: {
  title: string
  close: () => void
  children: ReactNode
  footer: ReactNode
  small?: boolean
  className?: string
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    dialog.querySelector<HTMLInputElement>('[data-first]')?.focus()
    return () => dialog.close()
  }, [])
  return (
    <dialog
      ref={ref}
      className={small ? 'small' : className}
      onCancel={(e) => {
        e.preventDefault()
        close()
      }}
    >
      <div className="dialog-title">
        {title}
        <div className="grow" />
        <Tool title={t('关闭', 'Close')} onClick={close}>
          <X />
        </Tool>
      </div>
      {children}
      <footer>
        <div className="grow" />
        {footer}
      </footer>
    </dialog>
  )
}

export function SearchBox({
  query,
  set,
  placeholder,
  focus = false,
}: {
  query: string
  set: (value: string) => void
  placeholder: string
  focus?: boolean
}) {
  return (
    <div className="searchbox">
      <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.35">
        <circle cx="6.7" cy="6.7" r="4.7" />
        <path d="m10.2 10.2 4 4" />
      </svg>
      <input
        type="text"
        placeholder={placeholder}
        value={query}
        onChange={(e) => set(e.target.value)}
        data-first={focus || undefined}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && query) {
            e.stopPropagation()
            e.preventDefault()
            set('')
          }
        }}
      />
      {query && (
        <Tool title={t('清除搜索', 'Clear Search')} onClick={() => set('')}>
          <X size={14} />
        </Tool>
      )}
    </div>
  )
}
