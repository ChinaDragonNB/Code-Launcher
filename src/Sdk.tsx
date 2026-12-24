import { t } from './locale'
import { useEffect, useState } from 'react'
import { File, FolderOpen, RefreshCw } from 'lucide-react'
import { base, homePath, pick, request } from './model'
import { Tool } from './ui'

const names = { java: 'JDK', node: 'Node.js', go: 'Go', python: 'Python', maven: 'Maven', gradle: 'Gradle' }
type Sdk = keyof typeof names
type Installed = Record<Sdk, string[]>
export type Defaults = Record<Sdk, string>

export function useInstalled(cwd: string) {
  const [installed, set] = useState<Installed>()
  const [revision, refresh] = useState(0)
  useEffect(() => {
    let alive = true
    const timer = setTimeout(() => {
      request<Installed>('installed', { cwd })
        .then((v) => {
          if (alive) set(v)
        })
        .catch(() => {})
    }, 160)
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [cwd, revision])
  return { installed, rescan: () => refresh((n) => n + 1) }
}

export function Runtime({
  sdk,
  value,
  installed,
  change,
  fail,
  global = false,
}: {
  sdk: Sdk
  value: string
  installed?: Installed
  change: (path: string) => void
  fail: (msg: string) => void
  global?: boolean
}) {
  const dir = sdk === 'java'
  const options = new Set(installed?.[sdk] ?? [])
  if (value) options.add(value)
  const title = dir
    ? t('选择 JAVA_HOME', 'Choose JAVA_HOME')
    : t('选择 ', 'Choose ') + names[sdk] + t(' 可执行文件', ' executable')
  return (
    <>
      <select aria-label={names[sdk]} title={value} value={value} onChange={(e) => change(e.target.value)}>
        <option value="">
          {global
            ? t('跟随系统环境', 'System default')
            : sdk === 'python'
              ? t('自动选择 .venv 或全局默认', 'Use .venv or global default')
              : sdk === 'node'
                ? t('自动选择 .nvmrc 或全局默认', 'Use .nvmrc or global default')
                : t('使用全局默认', 'Global default')}
        </option>
        {[...options].map((path) => (
          <option key={path} value={path}>
            {dir ? base(path.replace('/Contents/Home', '')) + '　' : ''}
            {homePath(path)}
          </option>
        ))}
      </select>
      <Tool
        title={title}
        onClick={async () => {
          try {
            const path = await pick(dir)
            if (path) change(path)
          } catch (e) {
            fail(String(e))
          }
        }}
      >
        {dir ? <FolderOpen /> : <File />}
      </Tool>
    </>
  )
}

export function SdkSettings({ defaults, change }: { defaults: Defaults; change: (v: Defaults) => void }) {
  const { installed, rescan } = useInstalled('')
  const [error, fail] = useState('')
  return (
    <div className="sdk-settings">
      <div className="row sdk-heading">
        <strong className="grow">{t('默认运行环境', 'Default runtimes')}</strong>
        <button className="ghost" onClick={rescan}>
          <RefreshCw size={14} />
          {t('重新检测', 'Rescan')}
        </button>
      </div>
      {(Object.keys(names) as Sdk[]).map((sdk) => (
        <div key={sdk} className="field">
          <div className="field-title">{names[sdk]}</div>
          <div className="row grow">
            <Runtime
              global
              sdk={sdk}
              installed={installed}
              value={defaults?.[sdk] ?? ''}
              change={(path) => change({ ...defaults, [sdk]: path })}
              fail={fail}
            />
          </div>
        </div>
      ))}
      <p className="hint">
        {t(
          '应用更改后，下次启动服务时生效。服务指定的环境优先，其次使用项目的 .venv 或 .nvmrc。项目自带的构建脚本优先于全局 Maven 和 Gradle。',
          'Changes take effect on the next run. Per-service settings take precedence over .venv and .nvmrc. Project wrappers take precedence over global Maven and Gradle.',
        )}
      </p>
      {error && <div className="error">{error}</div>}
    </div>
  )
}
