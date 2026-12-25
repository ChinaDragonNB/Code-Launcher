import { localize, t, type NativeMessage } from './locale'
import { useEffect, useState, type ReactNode } from 'react'
import { ChevronDown, CircleAlert, File, FolderOpen, Play } from 'lucide-react'
import {
  base,
  create,
  homePath,
  kinds,
  matches,
  pick,
  request,
  types,
  type Kind,
  type Scan,
  type Service,
} from './model'
import { Brand, Dialog, SearchBox, Tool } from './ui'
import { Runtime, useInstalled } from './Sdk'

type Close = { close: () => void }
type Commit = (services: Service[], run: boolean) => Promise<void>
type TextKey = Exclude<keyof Service, 'kind' | 'id' | 'worktree'>

function Row({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="field">
      <div className="field-title">{title}</div>
      <div className="row grow">{children}</div>
    </div>
  )
}

export function Config({
  initial,
  editing,
  close,
  commit,
}: { initial: Service; editing: boolean; commit: Commit } & Close) {
  const targetInfo: Record<Kind, [string, string]> = {
    spring: [
      t('主类', 'Main class'),
      t('自动检测，或填写完整类名', 'Detect automatically or enter qualified class name'),
    ],
    npm: [t('脚本', 'Script'), 'dev'],
    node: [t('脚本', 'Script'), 'server.js'],
    go: [t('运行目标', 'Target'), t('. 或 ./cmd/server', '. or ./cmd/server')],
    python: [
      t('脚本或模块', 'Script or module'),
      t('main.py 或 -m uvicorn main:app', 'main.py or -m uvicorn main:app'),
    ],
    jar: [t('JAR 文件', 'JAR file'), t('选择可执行 JAR 文件', 'Choose an executable JAR')],
    java: [
      t('主类或源文件', 'Class or source'),
      t('com.example.Main 或 Main.java', 'com.example.Main or Main.java'),
    ],
    cargo: [t('二进制目标', 'Binary'), t('默认目标', 'Default target')],
    maven: [t('目标', 'Goals'), 'spring-boot:run'],
    gradle: [t('任务', 'Tasks'), 'bootRun'],
    shell: [t('启动命令', 'Command'), t('输入要在 zsh 中运行的命令', 'Enter a zsh command')],
  }

  const [s, set] = useState(initial)
  const [error, fail] = useState('')
  const [pending, busy] = useState(false)
  const { installed } = useInstalled(s.cwd)
  const custom = s.kind === 'shell'
  const [scripts, setScripts] = useState<[string, string][]>([])
  const [command, preview] = useState<NativeMessage>()
  const [more, toggle] = useState(
    !!(
      initial.env ||
      initial.envFile ||
      initial.options ||
      (initial.kind === 'shell' && initial.cwd && initial.cwd !== '~')
    ),
  )
  const spring = s.kind === 'spring',
    npm = s.kind === 'npm',
    node = npm || s.kind === 'node',
    jvm = ['spring', 'java', 'jar', 'maven', 'gradle'].includes(s.kind)
  const update = (key: TextKey, value: string) => {
    fail('')
    set((old) => ({ ...old, [key]: value }))
  }
  useEffect(() => {
    let alive = true
    const t = setTimeout(() => {
      if (npm && s.cwd)
        request<[string, string][]>('scripts', { cwd: s.cwd })
          .then((v) => {
            if (alive) {
              setScripts(v)
              if (v.length) set((old) => (old.target ? old : { ...old, target: v[0][0] }))
            }
          })
          .catch(() => {})
      else setScripts([])
    }, 120)
    return () => {
      alive = false
      clearTimeout(t)
    }
  }, [s.cwd, npm])
  useEffect(() => {
    let alive = true
    if (s.kind === 'shell') return
    const t = setTimeout(
      () =>
        request<NativeMessage>('preview', { service: { ...s, name: s.name || '-' } })
          .then((v) => {
            if (alive) preview(v)
          })
          .catch(() => {
            if (alive) preview(undefined)
          }),
      80,
    )
    return () => {
      alive = false
      clearTimeout(t)
    }
  }, [s])
  function changeType(kind: Kind) {
    if (s.kind === kind) return
    set({
      ...create(kind, s.cwd),
      id: s.id,
      worktree: s.worktree,
      name: s.name,
      env: s.env,
      envFile: s.envFile,
    })
    fail('')
  }
  async function choose(key: TextKey, directory: boolean) {
    try {
      const path = await pick(directory)
      if (!path) return
      set((old) => {
        const copy = { ...old, [key]: key === 'envFile' && old.envFile ? old.envFile + '\n' + path : path }
        if (key === 'cwd' && (!old.name || old.name === base(old.cwd))) copy.name = base(path)
        if (key === 'cwd' && old.kind === 'npm') copy.target = ''
        return copy
      })
      fail('')
    } catch (e) {
      fail(String(e))
    }
  }
  function input(key: TextKey, hint: string, mode?: 'dir' | 'file', list?: string) {
    return (
      <>
        <input
          aria-label={hint}
          data-first={key === 'name' || undefined}
          placeholder={hint}
          value={s[key]}
          onChange={(e) => update(key, e.target.value)}
          list={list}
          spellCheck={false}
        />
        {mode && (
          <Tool
            className="browse"
            title={mode === 'dir' ? t('选择目录', 'Choose Directory') : t('选择文件', 'Choose File')}
            onClick={() => choose(key, mode === 'dir')}
          >
            {mode === 'dir' ? <FolderOpen /> : <File />}
          </Tool>
        )}
      </>
    )
  }
  async function submit(run: boolean) {
    busy(true)
    try {
      const next = { ...s, name: s.name.trim(), cwd: s.cwd.trim() || (custom ? '~' : '') }
      if (custom && !next.name) throw new Error(t('请填写运行名', 'Enter a run name'))
      if (custom && !next.target.trim()) throw new Error(t('请填写自定义启动命令', 'Enter a command'))
      await request('preview', { service: next })
      await commit([next], run)
    } catch (e) {
      fail(e instanceof Error ? e.message : String(e))
      busy(false)
    }
  }
  return (
    <Dialog
      title={
        custom
          ? editing
            ? t('编辑自定义启动', 'Edit Custom Command')
            : t('自定义启动', 'Custom Command')
          : editing
            ? t('编辑运行配置', 'Edit Configuration')
            : t('新建运行配置', 'New Run Configuration')
      }
      close={close}
      footer={
        <>
          <button className="btn" onClick={close}>
            {t('取消', 'Cancel')}
          </button>
          <button className="btn" disabled={pending} onClick={() => submit(true)}>
            <Play className="green" size={15} />
            {t('保存并运行', 'Save and Run')}
          </button>
          <button className="btn primary" disabled={pending} onClick={() => submit(false)}>
            {t('保存', 'Save')}
          </button>
        </>
      }
    >
      <div className="config-layout">
        <div className="type-list">
          <h4>{t('配置类型', 'Configuration type')}</h4>
          {kinds.map((k) => (
            <button
              key={k}
              className={'list-row ' + (s.kind === k ? 'selected' : '')}
              onClick={() => changeType(k)}
            >
              <Brand kind={k} />
              {types[k]}
            </button>
          ))}
        </div>
        <div
          className="config-fields"
          onKeyDown={(e) => {
            if (!pending && e.metaKey && e.key === 'Enter') {
              e.preventDefault()
              submit(true)
            }
          }}
        >
          {custom ? (
            <div className="custom-form">
              <label>
                <span>{t('运行名', 'Run name')}</span>
                {input('name', t('运行名', 'Run name'))}
              </label>
              <label>
                <span className="row">
                  {t('自定义启动命令', 'Custom command')}
                  <span className="grow" />
                  <small>zsh</small>
                </span>
                <textarea
                  className="code"
                  aria-label={t('自定义启动命令', 'Custom command')}
                  value={s.target}
                  rows={8}
                  spellCheck={false}
                  autoCapitalize="off"
                  autoCorrect="off"
                  placeholder={t(
                    '例如\ncd ~/Projects/web\nnpm run dev',
                    'Example\ncd ~/Projects/web\nnpm run dev',
                  )}
                  onChange={(e) => update('target', e.target.value)}
                />
              </label>
              <p className="hint">
                {t(
                  '支持多行命令。请让服务在前台运行，以便查看日志和停止进程。',
                  'Multiple lines supported. Keep the process in the foreground to capture logs and control it.',
                )}
              </p>
            </div>
          ) : (
            <>
              <Row title={t('名称', 'Name')}>{input('name', t('服务名称', 'Service name'))}</Row>
              <Row title={t('工作目录', 'Working directory')}>
                {input('cwd', t('选择项目目录', 'Choose project directory'), 'dir')}
              </Row>
              <div className="section-title">{t('启动配置', 'Run configuration')}</div>
              {spring && (
                <Row title={t('启动方式', 'Launch mode')}>
                  <select
                    aria-label={t('启动方式', 'Launch mode')}
                    value={s.mode || 'plugin'}
                    onChange={(e) => update('mode', e.target.value)}
                  >
                    <option value="direct">
                      {t('Java 直接启动 · 自动编译并解析类路径', 'Java · Build and resolve classpath')}
                    </option>
                    <option value="plugin">
                      {s.tool === 'gradle'
                        ? t('Gradle 插件 · bootRun', 'Gradle plugin · bootRun')
                        : t('Maven 插件 · spring-boot:run', 'Maven plugin · spring-boot:run')}
                    </option>
                  </select>
                </Row>
              )}
              {s.kind === 'java' && (
                <Row title={t('启动方式', 'Launch mode')}>
                  <select
                    value={s.mode}
                    onChange={(e) => set({ ...s, mode: e.target.value, tool: s.tool || 'maven' })}
                  >
                    <option value="">{t('Java · 手动类路径', 'Java · Manual classpath')}</option>
                    <option value="direct">
                      {t('Java · 自动编译并解析类路径', 'Java · Build and resolve classpath')}
                    </option>
                  </select>
                </Row>
              )}
              {(spring || (s.kind === 'java' && s.mode === 'direct')) && (
                <Row title={t('构建工具', 'Build tool')}>
                  <select value={s.tool} onChange={(e) => update('tool', e.target.value)}>
                    <option value="maven">Maven</option>
                    <option value="gradle">Gradle</option>
                  </select>
                </Row>
              )}
              {(s.mode === 'direct' || (spring && s.tool === 'maven')) && (
                <Row title={t('构建模块', 'Build module')}>
                  {input('moduleDir', t('默认使用工作目录', 'Use working directory'), 'dir')}
                </Row>
              )}
              {(jvm || node || s.kind === 'python' || s.kind === 'go') && (
                <Row
                  title={jvm ? 'JDK' : node ? 'Node.js' : s.kind === 'go' ? 'Go' : t('解释器', 'Interpreter')}
                >
                  <Runtime
                    sdk={jvm ? 'java' : node ? 'node' : s.kind === 'go' ? 'go' : 'python'}
                    installed={installed}
                    value={s.runtime}
                    change={(path) => update('runtime', path)}
                    fail={fail}
                  />
                </Row>
              )}
              {npm && (
                <Row title={t('包管理器', 'Package manager')}>
                  <select value={s.tool} onChange={(e) => update('tool', e.target.value)}>
                    {['npm', 'pnpm', 'yarn', 'bun'].map((t) => (
                      <option key={t}>{t}</option>
                    ))}
                  </select>
                </Row>
              )}
              {!(spring && s.tool === 'gradle' && s.mode !== 'direct') && (
                <Row title={targetInfo[s.kind][0]}>
                  {npm && scripts.length ? (
                    <select
                      value={s.target}
                      onChange={(e) => update('target', e.target.value)}
                      aria-label={t('脚本', 'Script')}
                    >
                      {!scripts.some(([key]) => key === s.target) && (
                        <option value={s.target}>{s.target}</option>
                      )}
                      {scripts.map(([key, cmd]) => (
                        <option key={key} value={key}>
                          {key}　{cmd}
                        </option>
                      ))}
                    </select>
                  ) : (
                    input(
                      'target',
                      targetInfo[s.kind][1],
                      ['jar', 'java', 'python', 'node'].includes(s.kind) ? 'file' : undefined,
                    )
                  )}
                </Row>
              )}
              {spring && (
                <Row title={t('激活的配置', 'Active profiles')}>
                  {input('profile', t('例如 local,dev', 'e.g. local,dev'))}
                </Row>
              )}
              <Row title={t('程序参数', 'Arguments')}>
                {input(
                  'args',
                  t('可选，使用引号包裹带空格的参数', 'Optional. Quote values containing spaces.'),
                )}
              </Row>
            </>
          )}
          <button type="button" className="disclosure" aria-expanded={more} onClick={() => toggle(!more)}>
            <ChevronDown size={14} style={{ transform: more ? '' : 'rotate(-90deg)' }} />
            {custom
              ? t('工作目录与环境变量', 'Working directory and environment')
              : t('环境变量与更多选项', 'Environment and more options')}
          </button>
          {more && (
            <>
              {custom && (
                <Row title={t('工作目录', 'Working directory')}>
                  {input('cwd', t('默认使用主目录 ~', 'Use home directory ~'), 'dir')}
                </Row>
              )}
              {!['shell', 'cargo'].includes(s.kind) && (
                <Row
                  title={
                    node
                      ? t('Node 选项', 'Node options')
                      : jvm
                        ? t('VM 选项', 'VM options')
                        : s.kind === 'go'
                          ? t('构建参数', 'Build flags')
                          : t('解释器选项', 'Interpreter flags')
                  }
                >
                  {input('options', t('可选', 'Optional'))}
                </Row>
              )}
              <Row title={t('.env 文件', '.env files')}>
                <textarea
                  aria-label={t('.env 文件', '.env files')}
                  className="env-files"
                  placeholder={t('每行一个相对或绝对路径', 'One relative or absolute path per line')}
                  value={s.envFile}
                  onChange={(e) => update('envFile', e.target.value)}
                  rows={Math.min(4, s.envFile.split('\n').length)}
                  spellCheck={false}
                />
                <Tool title={t('选择文件', 'Choose File')} onClick={() => choose('envFile', false)}>
                  <File />
                </Tool>
              </Row>
              <Row title={t('环境变量', 'Environment')}>
                <textarea
                  aria-label={t('环境变量', 'Environment')}
                  value={s.env}
                  onChange={(e) => update('env', e.target.value)}
                  rows={3}
                  placeholder={t(
                    '每行一个 KEY=value，会覆盖 .env 中的同名变量',
                    'One KEY=value per line. Overrides .env values.',
                  )}
                  spellCheck={false}
                />
              </Row>
              <div className="hint">
                {t(
                  '配置保存在本机。敏感值建议放在单独的 .env 文件中。',
                  'Saved locally. Use a separate .env file for secrets.',
                )}
              </div>
            </>
          )}
          {!custom && command && (
            <div className="preview">
              <span>{t('命令预览', 'Command preview')}</span>
              <code>{localize(command)}</code>
            </div>
          )}
        </div>
      </div>
      {error && (
        <div className="error">
          <CircleAlert size={16} />
          {error}
        </div>
      )}
    </Dialog>
  )
}

export function Importer({
  scan,
  cwd,
  existing,
  close,
  commit,
  manual,
}: { scan: Scan; cwd: string; existing: Service[]; commit: Commit; manual: () => void } & Close) {
  // Newly created objects and Rust responses may have different property order.
  const key = (s: Service) =>
    JSON.stringify(
      s,
      Object.keys(s)
        .filter((k) => k !== 'id' && k !== 'worktree')
        .sort(),
    )
  const known = new Set(existing.map(key))
  const fresh = scan.entries.filter((c) => !known.has(key(c.service)))
  const fromIdea = scan.entries.some((c) => c.source === 'JetBrains')
  const [onlyIdea, mode] = useState(fromIdea)
  const [ids, select] = useState<Set<string>>(
    () =>
      new Set(
        fresh
          .filter(({ source, service: s }) =>
            fromIdea
              ? source === 'JetBrains'
              : s.kind !== 'npm' || ['dev', 'app', 'serve', 'start'].includes(s.target),
          )
          .map((c) => c.service.id),
      ),
  )
  const [q, filter] = useState('')
  const [error, fail] = useState('')
  const rows = fresh.filter(
    (c) =>
      (!onlyIdea || c.source === 'JetBrains') &&
      (matches(c.service, q) ||
        [c.source, c.origin, c.service.moduleDir, c.service.profile, c.service.envFile]
          .join(' ')
          .toLowerCase()
          .includes(q.trim().toLowerCase())),
  )
  const skipped = Array.from(new Set(scan.skipped.map((item) => localize(item)))).join(t('、', ', '))
  function mark(items: Service[], yes: boolean) {
    const next = new Set(ids)
    for (const s of items) yes ? next.add(s.id) : next.delete(s.id)
    select(next)
  }
  return (
    <Dialog
      title={t('导入项目', 'Import Project')}
      close={close}
      footer={
        <>
          <button className="btn" onClick={close}>
            {t('取消', 'Cancel')}
          </button>
          <button className="btn" onClick={manual}>
            {t('手动配置', 'Configure Manually')}
          </button>
          <button
            className="btn primary"
            disabled={!ids.size}
            onClick={() =>
              commit(
                fresh.map((c) => c.service).filter((s) => ids.has(s.id)),
                false,
              ).catch((e) => fail(String(e)))
            }
          >
            {t('导入所选 (', 'Import Selected (')}
            {ids.size})
          </button>
        </>
      }
    >
      <div className="import-head row">
        <FolderOpen size={16} />
        <span className="grow ellipsis" title={cwd}>
          {homePath(cwd)}
        </span>
        <SearchBox focus query={q} set={filter} placeholder={t('筛选配置', 'Filter configurations')} />
      </div>
      {fromIdea && (
        <div className="row import-tabs">
          <button
            className={'tab ' + (onlyIdea ? 'chosen' : '')}
            onClick={() => {
              mode(true)
              select(
                new Set(
                  fresh
                    .filter((c) => c.source === 'JetBrains' && ids.has(c.service.id))
                    .map((c) => c.service.id),
                ),
              )
            }}
          >
            {t('IDEA 运行配置 (', 'IDEA Configurations (')}
            {fresh.filter((c) => c.source === 'JetBrains').length})
          </button>
          <button className={'tab ' + (!onlyIdea ? 'chosen' : '')} onClick={() => mode(false)}>
            {t('全部入口 (', 'All Entries (')}
            {fresh.length})
          </button>
          <span className="grow" />
          <small>
            {t('已选', 'Selected')} {ids.size}
          </small>
        </div>
      )}
      <div className="import-list">
        {rows.length > 0 && (
          <label className="row import-bar">
            <input
              type="checkbox"
              checked={rows.every((c) => ids.has(c.service.id))}
              onChange={(e) =>
                mark(
                  rows.map((c) => c.service),
                  e.target.checked,
                )
              }
            />
            {t('全选 (', 'Select All (')}
            {rows.length})<span className="grow" />
            {t('来源', 'Source')}
          </label>
        )}
        {rows.map(({ service: s, hint, source, origin, warnings }) => (
          <label className="row candidate" key={s.id}>
            <input type="checkbox" checked={ids.has(s.id)} onChange={(e) => mark([s], e.target.checked)} />
            <Brand kind={s.kind} />
            <span
              className="grow"
              title={[localize(hint), s.moduleDir, s.envFile].filter(Boolean).join('\n')}
            >
              <span className="row candidate-name">
                <span className="ellipsis">{s.name}</span>
                {s.profile && <small className="ellipsis profile">{s.profile}</small>}
                {s.envFile && (
                  <small className="ellipsis muted">{s.envFile.split('\n').map(base).join(', ')}</small>
                )}
              </span>
              <code className="ellipsis">{localize(hint)}</code>
            </span>
            <small className="candidate-source" title={origin || source}>
              {warnings.length > 0 && (
                <span className="check-warning">
                  {t('请核对', 'Check')} {warnings.map((note) => localize(note)).join(t('、', ', '))}
                </span>
              )}
              <span className="ellipsis">{origin || source}</span>
            </small>
          </label>
        ))}
        {!rows.length && (
          <div className="center-message">
            {q
              ? t('没有匹配的配置', 'No matching configurations')
              : scan.entries.length
                ? onlyIdea
                  ? t('已导入所有 IDEA 运行配置', 'All IDEA configurations are already imported')
                  : t('已导入该目录中的配置', 'All configurations here are already imported')
                : t('没有识别到启动配置，可手动添加服务', 'No configurations found. Add a service manually.')}
          </div>
        )}
      </div>
      <div className="hint import-hint">
        {scan.merged > 0 && (
          <div>
            {t('已合并 ', 'Merged ')}
            {scan.merged}
            {t(
              ' 条重复的 IDEA 配置',
              scan.merged === 1 ? ' duplicate IDEA configuration' : ' duplicate IDEA configurations',
            )}
          </div>
        )}
        {scan.limited
          ? t('已达到扫描上限，请选择更具体的子目录。', 'Scan limit reached. Select a subdirectory.')
          : ''}
        {scan.skipped.length > 0 && (
          <div className="check-warning ellipsis" title={skipped}>
            {t('已跳过', 'Skipped')} {scan.skipped.length}{' '}
            {t('项 ·', scan.skipped.length === 1 ? 'entry ·' : 'entries ·')} {skipped}
          </div>
        )}
        {t(
          '导入仅保存配置。运行前请确认你信任项目中的脚本。',
          'Import saves configurations only. Run scripts only from projects you trust.',
        )}
      </div>
      {error && <div className="error">{error}</div>}
    </Dialog>
  )
}
