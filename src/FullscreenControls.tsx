import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useEffect, useState } from 'react'
import { t } from './locale'
import './fullscreen.css'

// macOS hides the native title bar in a full-screen Space. Leave the normal window alone.
export function FullscreenControls() {
  const [fullscreen, show] = useState(false)
  useEffect(() => {
    if (!isTauri() || !navigator.platform.startsWith('Mac')) return
    const win = getCurrentWindow()
    let live = true
    const sync = async () => {
      const full = await win.isFullscreen()
      if (live) show(full)
    }
    const resize = win.onResized(sync)
    void sync()
    return () => {
      live = false
      void resize.then((off) => off())
    }
  }, [])

  if (!fullscreen) return null
  const win = getCurrentWindow()
  const close = t('关闭窗口', 'Close Window')
  const minimize = t('最小化', 'Minimize')
  const restore = t('退出全屏', 'Exit Full Screen')
  async function minimizeWindow() {
    await win.setFullscreen(false)
    // AppKit may ignore miniaturize during the Space transition even after
    // the first resize. Stop as soon as the native window accepts the request.
    for (let attempt = 0; attempt < 5; attempt++) {
      await new Promise((resolve) => window.setTimeout(resolve, 200))
      if (await win.isFullscreen()) continue
      await win.minimize()
      if (await win.isMinimized()) return
    }
  }

  return (
    <div className="fullscreen-controls" role="group" aria-label={t('窗口控制', 'Window controls')}>
      <button type="button" aria-label={close} title={close} onClick={() => win.close()}>
        <svg viewBox="0 0 14 14" aria-hidden="true">
          <path d="M4 4l6 6m0-6-6 6" />
        </svg>
      </button>
      <button type="button" aria-label={minimize} title={minimize} onClick={minimizeWindow}>
        <svg viewBox="0 0 14 14" aria-hidden="true">
          <path d="M3 7h8" />
        </svg>
      </button>
      <button type="button" aria-label={restore} title={restore} onClick={() => win.setFullscreen(false)}>
        <svg viewBox="0 0 14 14" aria-hidden="true">
          <path d="M2.5 6H6V2.5ZM11.5 8H8v3.5Z" />
        </svg>
      </button>
    </div>
  )
}
