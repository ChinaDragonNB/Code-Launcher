import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { CircleAlert, Laptop, UserRound, X } from 'lucide-react'
import { t } from './locale'
import { FullscreenControls } from './FullscreenControls'
import mark from './mark.svg'
import { request } from './model'
import { Dialog, Tool } from './ui'
import './subscription.css'

type Status = 'locked' | 'active'
type Props = { startup: true; enter: () => void } | { startup: false; close: () => void; lock: () => void }

const expires = '2099/1/1'
const issuedTo = 'BRUCE W / CHINADRAGONNB'
const licenseId = 'CL9BW7X4DN'

export function Subscription(props: Props) {
  const [status, setStatus] = useState<Status | undefined>(props.startup ? undefined : 'active')
  const [editing, setEditing] = useState(false)
  const [code, setCode] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const input = useRef<HTMLTextAreaElement>(null)
  const done = useRef<HTMLButtonElement>(null)
  const active = status === 'active'
  const details = active && !editing
  const canActivate = status === 'locked' || editing
  const title = t('管理订阅', 'Manage Subscriptions')

  useEffect(() => {
    if (!props.startup) return
    if (!isTauri()) {
      setError(t('请在 Code Launcher 桌面应用中激活。', 'Open the Code Launcher desktop app to activate.'))
      return
    }
    request<Status>('subscription_status')
      .then((saved) => {
        if (saved === 'active') props.enter()
        else setStatus(saved)
      })
      .catch((e) => setError(String(e)))
    request('menu_language', { english: document.documentElement.lang === 'en-US' }).catch((e) =>
      setError(String(e)),
    )
  }, [props.startup])

  useLayoutEffect(() => {
    if (busy) return
    if (details) done.current?.focus()
    else if (canActivate) input.current?.focus()
  }, [busy, canActivate, details])

  async function perform(action: () => Promise<void>) {
    if (busy) return
    setBusy(true)
    setError('')
    try {
      await action()
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }

  function changeForm(edit: boolean) {
    setError('')
    setCode('')
    setEditing(edit)
  }

  function close() {
    if (busy) return
    if (editing) return changeForm(false)
    if (!props.startup) return props.close()
    if (active) return props.enter()
    void perform(() => request<void>('confirm_quit'))
  }

  function activate() {
    if (!canActivate || !code.trim()) return
    void perform(async () => {
      if (!(await request<boolean>('activate', { code }))) {
        setError(t('激活码不正确，请重新输入。', 'Incorrect activation code. Try again.'))
        input.current?.focus()
        input.current?.select()
        return
      }
      changeForm(false)
      setStatus('active')
    })
  }

  function deactivate() {
    void perform(async () => {
      if (!(await request<boolean>('deactivate'))) {
        setError(
          t(
            '请先停止所有工作空间中的服务并关闭其他工作空间窗口，再停用订阅。',
            'Stop all services and close other workspace windows before deactivating.',
          ),
        )
        return
      }
      if (props.startup) setStatus('locked')
      else props.lock()
    })
  }

  // Don't flash the activation form while restoring a saved subscription.
  if (!status && !error) return null

  const body = (
    <div className="subscription-body">
      <div className="subscription-sidebar">
        <h4>{t('应用', 'Application')}</h4>
        <div className="subscription-product">
          <img src={mark} alt="" width={48} height={48} />
          <div>
            <strong>Code Launcher</strong>
            <span>{active ? t('有效期至 ', 'Active until ') + expires : t('未激活', 'Not activated')}</span>
          </div>
        </div>
      </div>
      <section className="subscription-content">
        <h1>Code Launcher</h1>
        <p aria-live="polite">
          {details ? t('Ultimate 订阅', 'Ultimate subscription') : t('无订阅', 'No subscription')}
        </p>
        {details ? (
          <>
            <div className="subscription-license">
              <p>
                {t('授权给 ', 'Issued to ')}
                {issuedTo}
              </p>
              <div>
                <span>
                  {t('有效期至 ', 'Valid through ')}
                  {expires}
                </span>
                <span className="muted">
                  {t('许可证 ID', 'License ID')} {licenseId}
                </span>
              </div>
            </div>
            <div className="subscription-actions">
              <button className="btn" disabled={busy} onClick={() => changeForm(true)}>
                {t('激活其他订阅…', 'Activate Another Subscription…')}
              </button>
              <button className="btn" disabled={busy} onClick={deactivate}>
                {t('停用订阅', 'Deactivate Subscription')}
              </button>
            </div>
          </>
        ) : (
          <form
            onSubmit={(event) => {
              event.preventDefault()
              activate()
            }}
          >
            <label htmlFor="activation-code">{t('激活码', 'Activation code')}</label>
            <textarea
              id="activation-code"
              ref={input}
              value={code}
              spellCheck={false}
              autoComplete="off"
              autoCapitalize="off"
              autoCorrect="off"
              disabled={!canActivate}
              readOnly={busy}
              aria-invalid={!!error}
              aria-describedby={error ? 'subscription-error' : undefined}
              placeholder={t('输入或粘贴激活码', 'Enter or paste your activation code')}
              onChange={(e) => {
                setCode(e.target.value)
                setError('')
              }}
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing) return
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault()
                  if (!e.repeat) activate()
                } else if (e.key === 'Escape' && props.startup) {
                  changeForm(false)
                }
              }}
            />
            <div className="subscription-actions">
              <button type="submit" className="btn primary" disabled={busy || !canActivate || !code.trim()}>
                {t('激活', 'Activate')}
              </button>
              {code && (
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={() => {
                    changeForm(editing)
                    input.current?.focus()
                  }}
                >
                  {t('清空', 'Clear')}
                </button>
              )}
            </div>
          </form>
        )}
        {error && (
          <div className="subscription-error" id="subscription-error" role="alert">
            <CircleAlert size={16} />
            <div className="grow">{error}</div>
            {status && (
              <Tool title={t('关闭提示', 'Dismiss')} onClick={() => setError('')}>
                <X />
              </Tool>
            )}
          </div>
        )}
      </section>
    </div>
  )

  const footer = (
    <>
      <span className="subscription-user row">
        {active ? (
          <>
            <UserRound size={16} />
            BRUCE W
          </>
        ) : (
          <>
            <Laptop size={16} />
            {t('本机', 'Local')}
          </>
        )}
      </span>
      <button
        ref={done}
        data-first={details || undefined}
        className={details ? 'btn primary' : 'btn'}
        disabled={busy}
        onClick={close}
        title={
          props.startup && details ? t('关闭并进入 Code Launcher', 'Continue to Code Launcher') : undefined
        }
      >
        {editing ? t('取消', 'Cancel') : active ? t('关闭', 'Close') : t('退出', 'Quit')}
      </button>
    </>
  )

  return props.startup ? (
    <div className="subscription subscription-window">
      <div className="dialog-title" data-tauri-drag-region>
        <FullscreenControls />
        {title}
      </div>
      {body}
      <footer>{footer}</footer>
    </div>
  ) : (
    <Dialog title={title} className="subscription" close={close} footer={footer}>
      {body}
    </Dialog>
  )
}
