import { localize, t, type NativeMessage } from './locale'
import {
  ArrowDownToLine,
  Check,
  Copy,
  Eraser,
  FileSliders,
  Maximize2,
  Minimize2,
  Minus,
  Pencil,
  Search,
  SquareTerminal,
  WrapText,
} from 'lucide-react'
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { homePath, label, request, type Service, type Status } from './model'
import { Brand, SearchBox, StatusDot, Tool } from './ui'
import { appendLogs, type ConsoleLine, type ConsoleLog, type LogBatch } from './consoleLog'

const LogLine = memo(function LogLine({
  line,
  timeFormat,
}: {
  line: ConsoleLine
  timeFormat: Intl.DateTimeFormat
}) {
  return (
    <div className={'log-line ' + line.stream}>
      <time>{timeFormat.format(line.time)}</time>
      <span>
        {line.spans?.map(({ text, style, className }, i) => {
          if (className)
            return (
              <b key={i} className={className}>
                {text}
              </b>
            )
          if (!style) return text
          return (
            <span key={i} style={style}>
              {text}
            </span>
          )
        }) ?? line.text}
      </span>
    </div>
  )
})

type Props = {
  workspaceId: string
  locale: string
  language: string
  s: Service
  status?: Status
  edit: () => void
  hide: () => void
  max: boolean
  maximize: () => void
  notify: (msg: string) => void
}
export function Console({
  s,
  status,
  edit,
  hide,
  max,
  maximize,
  notify,
  locale,
  language,
  workspaceId,
}: Props) {
  const timeFormat = useMemo(
    () => new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit', second: '2-digit' }),
    [locale],
  )
  const number = (v: number) =>
    v.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 })
  const [{ lines }, setLog] = useState<ConsoleLog>({ lines: [] })
  const [preview, show] = useState<NativeMessage>()
  const command = preview && localize(preview, language)
  const [tab, select] = useState<'logs' | 'config'>('logs')
  const [query, filter] = useState('')
  const [searching, search] = useState(false)
  const [wrap, setWrap] = useState(true)
  const [follow, setFollow] = useState(true)
  const [copied, copy] = useState(false)
  const cursor = useRef(0)
  const viewport = useRef<HTMLDivElement>(null)
  const seq = status?.seq ?? 0
  const ports = status && [...status.ports, ...status.udp.map((port) => port + '/udp')].join(', ')
  const elapsed = status?.listenMs ?? status?.launchMs
  const timing = elapsed == null ? '' : elapsed < 1000 ? elapsed + ' ms' : (elapsed / 1000).toFixed(2) + ' s'
  const timingLabel = status?.listenMs == null ? t('进程启动', 'Launch') : t('首次监听', 'First listen')
  useEffect(() => {
    let current = true
    request<NativeMessage>('preview', { service: s })
      .then((cmd) => {
        if (current) show(cmd)
      })
      .catch(() => {})
    return () => {
      current = false
    }
  }, [s])
  useEffect(() => {
    if (seq <= cursor.current) return
    let live = true
    const after = cursor.current
    request<LogBatch>('logs', { workspaceId, id: s.id, after })
      .then((more) => {
        if (!live || after !== cursor.current) return
        cursor.current = more.seq
        setLog((old) => appendLogs(old, more))
      })
      .catch((e) => notify(String(e)))
    return () => {
      live = false
    }
  }, [s.id, seq, notify, workspaceId])
  const visible = useMemo(() => {
    const localized = lines.map((line) => (line.en ? { ...line, text: localize(line, language) } : line))
    const term = query.toLowerCase()
    return term ? localized.filter((line) => line.text.toLowerCase().includes(term)) : localized
  }, [lines, query, language])
  useLayoutEffect(() => {
    if (follow && viewport.current) viewport.current.scrollTop = viewport.current.scrollHeight
  }, [visible, wrap, follow, tab, max])
  async function clear() {
    try {
      cursor.current = await request<number>('clear', { workspaceId, id: s.id })
      setLog({ lines: [] })
      setFollow(true)
    } catch (e) {
      notify(String(e))
    }
  }
  async function clipboard() {
    try {
      const body = visible.map((l) => l.text).join('\n')
      await navigator.clipboard.writeText(body)
      copy(true)
      setTimeout(() => copy(false), 1300)
    } catch {
      notify(t('无法复制，请选中日志后按 ⌘C', 'Copy failed. Select logs and press ⌘C.'))
    }
  }
  return (
    <>
      <div className="panel-head console-head">
        <button className={'tab ' + (tab === 'logs' ? 'chosen' : '')} onClick={() => select('logs')}>
          <SquareTerminal size={16} />
          {t('控制台', 'Console')}
        </button>
        <button className={'tab ' + (tab === 'config' ? 'chosen' : '')} onClick={() => select('config')}>
          <FileSliders size={15} />
          {t('运行配置', 'Configuration')}
        </button>
        <div className="divider" />
        <div className="row grow console-name">
          <Brand kind={s.kind} />
          <span className="ellipsis">{s.name}</span>
          <StatusDot status={status} />
        </div>
        {tab === 'logs' && (
          <>
            <Tool
              title={t('查找日志', 'Find in Logs')}
              aria-pressed={searching}
              onClick={() => {
                search(!searching)
                filter('')
              }}
            >
              <Search />
            </Tool>
            <Tool title={t('自动换行', 'Soft Wrap')} aria-pressed={wrap} onClick={() => setWrap(!wrap)}>
              <WrapText />
            </Tool>
            <Tool
              title={t('滚动到末尾', 'Scroll to End')}
              aria-pressed={follow}
              onClick={() => {
                setFollow(true)
                if (viewport.current) viewport.current.scrollTop = viewport.current.scrollHeight
              }}
            >
              <ArrowDownToLine />
            </Tool>
            <Tool title={t('复制日志', 'Copy Logs')} onClick={clipboard} disabled={!visible.length}>
              {copied ? <Check className="green" /> : <Copy />}
            </Tool>
            <Tool title={t('清空控制台', 'Clear Console')} onClick={clear} disabled={!lines.length}>
              <Eraser />
            </Tool>
          </>
        )}
        <div className="divider" />
        <Tool
          title={max ? t('恢复面板', 'Restore Panel') : t('最大化控制台', 'Maximize Console')}
          onClick={maximize}
        >
          {max ? <Minimize2 /> : <Maximize2 />}
        </Tool>
        <Tool title={t('隐藏控制台  ⌘4', 'Hide Console  ⌘4')} onClick={hide}>
          <Minus />
        </Tool>
      </div>
      {status?.active && (
        <div className="row metrics">
          {s.kind === 'spring' && s.profile && (
            <span
              className="ellipsis"
              title={t('运行配置中的 Profile', 'Configured Spring profile') + ' · ' + s.profile}
            >
              Profile <b>{s.profile}</b>
            </span>
          )}
          {ports && (
            <span className="ellipsis" title={ports}>
              {t('端口', 'Ports')} <b>{ports}</b>
            </span>
          )}
          <span title={t('该进程组的 CPU 使用率', 'Process group CPU usage')}>
            CPU <b>{number(status.cpu)}%</b>
          </span>
          <span title={t('该进程组的常驻内存总和', 'Total resident memory of this process group')}>
            {t('内存', 'Memory')} <b>{number(status.rss / 1024)} MB</b>
          </span>
          {timing && (
            <span title={t('从点击运行开始计算，包含构建时间', 'Includes time spent building')}>
              {timingLabel} <b>{timing}</b>
            </span>
          )}
        </div>
      )}
      {tab === 'logs' ? (
        <>
          {searching && (
            <div
              className="find-log row"
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  search(false)
                  filter('')
                }
              }}
            >
              <SearchBox query={query} set={filter} placeholder={t('筛选日志', 'Filter logs')} focus />
              <small>
                {visible.length} {t('行', visible.length === 1 ? 'line' : 'lines')}
              </small>
            </div>
          )}
          <div
            className={'console-view ' + (wrap ? 'wrap' : '')}
            ref={viewport}
            onScroll={(e) => {
              const el = e.currentTarget
              setFollow(el.scrollHeight - el.clientHeight - el.scrollTop < 8)
            }}
          >
            {visible.length ? (
              visible.map((line) => <LogLine timeFormat={timeFormat} line={line} key={line.seq} />)
            ) : query ? (
              <div className="muted">{t('没有匹配的日志', 'No matching logs')}</div>
            ) : (
              <div className="ready">
                <div>
                  <span className="muted">{t('工作目录', 'Working directory')}　</span>
                  {homePath(s.cwd)}
                </div>
                <div>
                  <span className="muted">{t('启动命令', 'Command')}　</span>
                  {command}
                </div>
                <div className="muted">
                  {status?.active
                    ? t('正在等待服务输出…', 'Waiting for output…')
                    : seq
                      ? t('控制台已清空', 'Console cleared')
                      : t('运行后在此查看日志', 'Run the service to view output')}
                </div>
              </div>
            )}
          </div>
        </>
      ) : (
        <div className="config-summary">
          <Tool title={t('编辑运行配置', 'Edit Configuration')} disabled={!!status?.active} onClick={edit}>
            <Pencil />
          </Tool>
          {[
            [t('服务类型', 'Type'), label(s)],
            [t('工作目录', 'Working directory'), homePath(s.cwd)],
            [t('构建模块', 'Build module'), s.moduleDir],
            [t('退出码', 'Exit code'), status?.exitCode == null ? '' : String(status.exitCode)],
            [t('启动命令', 'Command'), s.kind === 'shell' ? s.target : command],
            [timingLabel, timing],
            [t('运行环境', 'Runtime'), s.runtime],
            [t('激活的配置', 'Active profiles'), s.profile],
            [t('环境文件', 'Env files'), s.envFile],
            [
              t('环境变量', 'Environment'),
              s.env
                .split('\n')
                .filter(Boolean)
                .map((k) => k.split('=')[0])
                .join(', '),
            ],
          ]
            .filter(([, v]) => v)
            .map(([k, v]) => (
              <div key={k}>
                <span>{k}</span>
                <code>{v}</code>
              </div>
            ))}
        </div>
      )}
    </>
  )
}
