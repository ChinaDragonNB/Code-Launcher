import { useEffect, useRef, useState, type ReactNode } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { ArrowLeft, ArrowRight, ChevronDown, ChevronRight, CircleHelp, Pin } from 'lucide-react'
import { Dialog, SearchBox, Tool } from './ui'
import { type Defaults, SdkSettings } from './Sdk'
import { face, locale, region, standard, type Preferences } from './preferences'
import { request } from './model'
import { shortcuts } from './shortcuts'
import './settings.css'

type Page = 'appearance' | 'language' | 'font' | 'keys' | 'sdk' | 'samples'
type Text = (cn: string, en: string) => string
const fontNames = [
  'JetBrains Mono',
  'Menlo',
  'Monaco',
  'Courier New',
  'Arial',
  'Helvetica Neue',
  'PingFang SC',
]
function Toggle({
  checked,
  onChange,
  children,
}: {
  checked: boolean
  onChange: (checked: boolean) => void
  children: ReactNode
}) {
  return (
    <label className="pref-check">
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} />
      <span>{children}</span>
    </label>
  )
}
function Numeric({
  label,
  value,
  min,
  max,
  step = 1,
  onChange,
  disabled = false,
}: {
  label: string
  value: number
  min: number
  max: number
  step?: number
  onChange: (n: number) => void
  disabled?: boolean
}) {
  const [raw, set] = useState(String(value))
  useEffect(() => set(String(value)), [value])
  return (
    <label className="row">
      {label}
      <input
        aria-label={label}
        disabled={disabled}
        type="number"
        value={raw}
        min={min}
        max={max}
        step={step}
        onChange={(e) => {
          set(e.target.value)
          const n = e.target.valueAsNumber
          if (n >= min && n <= max && e.target.validity.valid) onChange(n)
        }}
        onBlur={() => set(String(value))}
      />
    </label>
  )
}
type Args = {
  p: Preferences
  set: <K extends keyof Preferences>(key: K, v: Preferences[K]) => void
  l: Text
  fonts: string[]
}
function Appearance({ p, set, l, fonts }: Args) {
  const check = (
    key: 'compact' | 'guide' | 'tight' | 'showPath' | 'tint' | 'menuIcons' | 'clock' | 'metrics',
    label: string,
  ) => (
    <Toggle checked={p[key]} onChange={(v) => set(key, v)}>
      {label}
    </Toggle>
  )
  return (
    <div className="pref-scroll">
      <div className="pref-line">
        <label className="row">
          {l('主题', 'Theme')}
          <select value={p.theme} disabled={p.sync} onChange={(e) => set('theme', e.target.value)}>
            <option value="light">Islands Light</option>
            <option value="dark">Islands Dark</option>
          </select>
        </label>
        <Toggle checked={p.sync} onChange={(v) => set('sync', v)}>
          {l('跟随系统', 'Sync with OS')}
        </Toggle>
      </div>
      <div className="pref-line ui-font">
        <Toggle checked={p.customUI} onChange={(v) => set('customUI', v)}>
          {l('自定义界面字体', 'Use custom font')}
        </Toggle>
        <select
          aria-label={l('界面字体', 'UI font')}
          disabled={!p.customUI}
          value={p.uiFont}
          onChange={(e) => set('uiFont', e.target.value)}
        >
          <option value="">{l('系统字体', 'System font')}</option>
          {fonts.map((f) => (
            <option key={f}>{f}</option>
          ))}
        </select>
        <Numeric
          label={l('大小', 'Size')}
          value={p.uiSize}
          min={11}
          max={17}
          onChange={(v) => set('uiSize', v)}
          disabled={!p.customUI}
        />
      </div>
      {p.customUI && (
        <div className="ui-font-sample" style={{ fontFamily: face(p.uiFont), fontSize: p.uiSize }}>
          Code Launcher　{l('本地服务 · 运行配置', 'Local services · Run configurations')}
        </div>
      )}
      <div className="section-title">{l('界面选项', 'UI Options')}</div>
      <div className="pref-checks">
        <div>
          {check('compact', l('紧凑模式', 'Compact mode'))}
          <p>{l('减小服务树与列表的行距', 'Use less vertical space in service lists')}</p>
        </div>
        {check('menuIcons', l('显示菜单图标', 'Display icons in menus'))}
        {check('showPath', l('在标题栏显示工作目录', 'Show working directory in header'))}
        {check('tint', l('使用彩色工具栏背景', 'Tint the main toolbar'))}
      </div>
      <div className="section-title">{l('树视图', 'Tree Views')}</div>
      <div className="pref-checks">
        {check('guide', l('显示缩进参考线', 'Show indent guides'))}
        {check('tight', l('使用较小的缩进', 'Use smaller indents'))}
      </div>
      <div className="section-title">{l('工具窗口', 'Tool Windows')}</div>
      <div className="pref-checks">
        {check('clock', l('显示日志时间', 'Show log timestamps'))}
        {check('metrics', l('显示服务总 CPU 和内存', 'Show total CPU and memory'))}
      </div>
    </div>
  )
}
function Fonts({ p, set, l, fonts }: Args) {
  return (
    <div className="font-layout">
      <div className="pref-scroll">
        <label className="row">
          {l('字体', 'Font')}
          <select value={p.mono} onChange={(e) => set('mono', e.target.value)}>
            {fonts.map((f) => (
              <option key={f}>{f}</option>
            ))}
          </select>
        </label>
        <div className="pref-line">
          <Numeric
            label={l('大小', 'Size')}
            value={p.fontSize}
            min={9}
            max={32}
            step={0.5}
            onChange={(v) => set('fontSize', v)}
          />
          <Numeric
            label={l('行高', 'Line height')}
            value={p.lineHeight}
            min={1}
            max={3}
            step={0.1}
            onChange={(v) => set('lineHeight', v)}
          />
        </div>
        <Toggle checked={p.ligatures} onChange={(v) => set('ligatures', v)}>
          {l('启用连字', 'Enable ligatures')}
        </Toggle>
        <p className="hint">
          {l(
            '用于控制台日志、启动命令和命令预览。',
            'Applies to console output, startup commands and previews.',
          )}
        </p>
        <button
          className="link"
          onClick={() => {
            for (const k of ['mono', 'fontSize', 'lineHeight', 'ligatures'] as const) set(k, standard[k])
          }}
        >
          {l('恢复默认值', 'Restore defaults')}
        </button>
      </div>
      <div
        className="font-sample"
        style={{
          fontFamily: face(p.mono),
          fontSize: p.fontSize,
          lineHeight: p.lineHeight,
          fontVariantLigatures: p.ligatures ? 'normal' : 'none',
        }}
      >
        <div
          contentEditable
          suppressContentEditableWarning
          spellCheck={false}
          role="textbox"
          aria-label={l('字体预览', 'Font preview')}
        >
          {'$ npm run dev\n\n12:28:30  INFO  ' +
            l('服务已启动\n正在监听', 'Service started\nListening on') +
            ' 127.0.0.1:8080\n' +
            l('已连接到本地服务。\n\n常规', 'Connected to the local service.\n\nRegular') +
            '\nabcdefghijklmnopqrstuvwxyz\nABCDEFGHIJKLMNOPQRSTUVWXYZ\n0123456789 (){}[]\n-> => != <= >= === + - * /'}
        </div>
        <strong>{'\n' + l('粗体', 'Bold') + '\nAaBbCc 0123456789\n'}</strong>
        <small>{l('可在上方输入文字预览', 'Type above to preview')}</small>
      </div>
    </div>
  )
}
function Language({ p, set, l }: Args) {
  const loc = region(p)
  return (
    <div className="pref-scroll languages">
      <label>
        <span>{l('语言', 'Language')}</span>
        <select value={p.language} onChange={(e) => set('language', e.target.value)}>
          <option value="system">{l('跟随系统', 'System default')}</option>
          <option value="zh-CN">简体中文</option>
          <option value="en-US">English</option>
        </select>
      </label>
      <p>
        {l('应用后立即切换语言，无需重启服务。', 'Changes apply immediately without restarting services.')}
      </p>
      <label>
        <span>{l('地区', 'Region')}</span>
        <select value={p.region} onChange={(e) => set('region', e.target.value)}>
          <option value="system">{l('跟随系统', 'System default')}</option>
          {Object.entries({
            'zh-CN': l('中国大陆', 'China Mainland'),
            'zh-HK': l('中国香港', 'Hong Kong'),
            'en-US': l('美国', 'United States'),
            'en-GB': l('英国', 'United Kingdom'),
            'en-SG': l('新加坡', 'Singapore'),
            'ja-JP': l('日本', 'Japan'),
            'de-DE': l('德国', 'Germany'),
          }).map(([key, name]) => (
            <option value={key} key={key}>
              {name}
            </option>
          ))}
        </select>
      </label>
      <p>{l('影响日志时间和资源占用的数字格式。', 'Used for log timestamps and resource usage numbers.')}</p>
      <div className="section-title">{l('格式预览', 'Format preview')}</div>
      <div className="locale-example">
        {new Date(2026, 11, 24, 14, 30, 8).toLocaleTimeString(loc)}　{' '}
        {new Intl.NumberFormat(loc, { minimumFractionDigits: 1 }).format(1234.5)} MB
      </div>
    </div>
  )
}

type Props = {
  close: () => void
  preferences: Preferences
  apply: (v: Preferences) => void
  sample: () => void
  hasSample: boolean
  removeSample: () => void
}
export function Settings({ close, preferences, apply, sample, hasSample, removeSample }: Props) {
  // Only keep local edits. Settings applied in another workspace are shared.
  const [changes, edit] = useState<Partial<Preferences>>({})
  const p = { ...preferences, ...changes }
  const [paths, editPaths] = useState<Partial<Defaults>>({})
  const [base, setBase] = useState<Defaults>()
  const sdk = base && { ...base, ...paths }
  function setSdk(next: Defaults) {
    if (!base) return
    const changed: Partial<Defaults> = {}
    for (const key of Object.keys(next) as (keyof Defaults)[]) {
      if (next[key] !== base[key]) changed[key] = next[key]
    }
    editPaths(changed)
  }
  const [busy, wait] = useState(false)
  const [error, fail] = useState('')
  const [fonts, fontList] = useState(fontNames)
  const [query, search] = useState('')
  const [folded, fold] = useState<string[]>([])
  const [pin, fix] = useState(localStorage.settingsPin || '')
  const [history, stack] = useState<Page[]>([
    (['appearance', 'language', 'font', 'keys', 'sdk', 'samples'] as Page[]).find((v) => v === pin) ??
      'appearance',
  ])
  const [index, seek] = useState(0)
  const [help, show] = useState(false)
  const submitted = useRef(false)
  const l: Text = (cn, en) => (locale(preferences) === 'en-US' ? en : cn)
  const set: Args['set'] = (k, v) => edit((prev) => ({ ...prev, [k]: v }))
  const args = { p, set, l, fonts }
  const groups = [
    { id: 'ui', name: l('外观与行为', 'Appearance & Behavior'), items: ['appearance', 'language'] as Page[] },
    { id: 'console', name: l('控制台', 'Console'), items: ['font'] as Page[] },
    { id: 'run', name: l('构建与运行', 'Build & Execution'), items: ['sdk', 'samples'] as Page[] },
    { id: 'keys', name: '', items: ['keys'] as Page[] },
  ]
  const labels: Record<Page, string> = {
    appearance: l('外观', 'Appearance'),
    language: l('语言和地区', 'Language and Region'),
    font: l('字体', 'Font'),
    keys: l('快捷键', 'Keymap'),
    sdk: l('SDK 管理', 'SDKs'),
    samples: l('示例项目', 'Sample Projects'),
  }
  const tags: Record<Page, string> = {
    appearance: 'appearance theme dark light layout compact 主题 外观 紧凑服务树 内存 CPU',
    language: 'language region lang locale 语言 地区 英文 中文',
    font: 'font ligatures mono 字体 连字 大小 行高',
    keys: 'keymap shortcut 快捷键',
    sdk: 'sdk java jdk node python go gradle maven 环境',
    samples: 'sample 示例项目',
  }
  const pages = groups
    .map((g) => ({
      ...g,
      items: g.items.filter((page) =>
        (g.name + ' ' + labels[page] + ' ' + tags[page]).toLowerCase().includes(query.trim().toLowerCase()),
      ),
    }))
    .filter((g) => g.items.length)
  const available = pages.flatMap((g) => g.items)
  const page = available.includes(history[index]) ? history[index] : available[0]
  const parent = groups.find((g) => g.items.includes(page))
  const sdkChanged = Object.keys(paths).length > 0
  const dirty = JSON.stringify(p) !== JSON.stringify(preferences) || sdkChanged
  useEffect(() => {
    request<Defaults>('sdk_defaults')
      .then(setBase)
      .catch((e) => fail(String(e)))
    request<string[]>('font_families')
      .then((f) => fontList([...new Set([...fontNames, ...f])]))
      .catch(() => {})
    if (!isTauri()) return
    const sync = listen<Defaults>('sdk-changed', ({ payload }) => setBase(payload))
    return () => {
      void sync.then((off) => off())
    }
  }, [])
  function go(id: Page) {
    if (history[index] !== id) {
      stack([...history.slice(0, index + 1), id])
      seek(index + 1)
    }
    show(false)
  }
  async function save(done: boolean) {
    if (submitted.current) return
    submitted.current = true
    wait(true)
    fail('')
    try {
      if (sdk && sdkChanged) {
        await request('save_defaults', { defaults: sdk })
        setBase(sdk)
        editPaths({})
      }
      apply(p)
      edit({})
      if (done) close()
    } catch (e) {
      fail(String(e))
    } finally {
      submitted.current = false
      wait(false)
    }
  }
  const navigate = (n: number) => {
    search('')
    seek(n)
    fold([])
    show(false)
  }
  return (
    <Dialog
      title={l('设置', 'Settings') + ' – Code Launcher'}
      className="settings-dialog"
      close={() => {
        if (!busy) close()
      }}
      footer={
        <>
          <Tool
            className="pref-help"
            title={l('设置帮助', 'Settings help')}
            aria-pressed={help}
            onClick={() => show(!help)}
          >
            <CircleHelp />
          </Tool>
          {error && (
            <span className="error ellipsis" title={error}>
              {error}
            </span>
          )}
          <button className="btn" disabled={busy} onClick={close}>
            {l('取消', 'Cancel')}
          </button>
          <button className="btn" disabled={busy || !dirty} onClick={() => save(false)}>
            {l('应用', 'Apply')}
          </button>
          <button className="btn primary" disabled={busy} onClick={() => save(true)}>
            {l('确定', 'OK')}
          </button>
        </>
      }
    >
      <div className="prefs">
        <div className="pref-sidebar">
          <SearchBox query={query} set={search} placeholder={l('搜索设置', 'Search settings')} focus />
          {pages.map((g) => {
            const open = !!query || !folded.includes(g.id)
            return (
              <div key={g.id}>
                {g.name && (
                  <button
                    className="pref-group"
                    aria-expanded={open}
                    onClick={() => {
                      if (!query) fold(open ? [...folded, g.id] : folded.filter((k) => k !== g.id))
                    }}
                  >
                    {open ? <ChevronDown /> : <ChevronRight />}
                    {g.name}
                  </button>
                )}
                {open &&
                  g.items.map((id) => (
                    <button
                      key={id}
                      className={'pref-leaf ' + (!g.name ? 'top ' : '') + (page === id ? 'chosen' : '')}
                      aria-current={page === id}
                      onClick={() => go(id)}
                    >
                      {labels[id]}
                    </button>
                  ))}
              </div>
            )
          })}
          {!page && <p className="hint">{l('未找到设置', 'No matching settings')}</p>}
        </div>
        <div className="pref-main">
          {page ? (
            <>
              <div className="pref-breadcrumb row">
                {parent?.name && (
                  <>
                    {parent.name}
                    <ChevronRight size={14} />
                  </>
                )}
                {labels[page]}
                <div className="grow" />
                <Tool disabled={!index} title={l('后退', 'Back')} onClick={() => navigate(index - 1)}>
                  <ArrowLeft />
                </Tool>
                <Tool
                  disabled={index === history.length - 1}
                  title={l('前进', 'Forward')}
                  onClick={() => navigate(index + 1)}
                >
                  <ArrowRight />
                </Tool>
                <Tool
                  title={l('下次打开此页', 'Open this page by default')}
                  aria-pressed={pin === page}
                  onClick={() => {
                    const v = pin === page ? '' : page
                    localStorage.settingsPin = v
                    fix(v)
                  }}
                >
                  <Pin />
                </Tool>
              </div>
              {help && (
                <p className="pref-tip">
                  {l(
                    '左侧搜索或选择设置。图钉决定下次打开的页面。应用会保留窗口，确定会保存并关闭。',
                    'Search or select a page on the left. Pin a page to open it by default. Apply saves changes and keeps this window open.',
                  )}
                </p>
              )}
              <div className="pref-body" key={page}>
                {page === 'appearance' && <Appearance {...args} />}
                {page === 'font' && <Fonts {...args} />}
                {page === 'language' && <Language {...args} />}
                {page === 'sdk' && (
                  <div className="pref-scroll">{sdk && <SdkSettings defaults={sdk} change={setSdk} />}</div>
                )}
                {page === 'keys' && (
                  <div className="pref-scroll">
                    {shortcuts.map(([cn, en, k]) => (
                      <div key={k} className="row key-row">
                        {l(cn, en)}
                        <span className="grow" />
                        <kbd>{k}</kbd>
                      </div>
                    ))}
                  </div>
                )}
                {page === 'samples' && (
                  <div className="pref-scroll">
                    <p>Spring Boot · npm · Go · Python</p>
                    <br />
                    <button
                      className="btn"
                      disabled={dirty || busy}
                      onClick={hasSample ? removeSample : sample}
                    >
                      {hasSample ? l('移除示例配置', 'Remove samples') : l('载入示例配置', 'Load samples')}
                    </button>
                    {dirty && <p className="hint">{l('请先应用设置更改。', 'Apply settings first.')}</p>}
                  </div>
                )}
              </div>
            </>
          ) : (
            <div className="center-message">{l('请尝试其他关键词', 'Try another search')}</div>
          )}
        </div>
      </div>
    </Dialog>
  )
}
