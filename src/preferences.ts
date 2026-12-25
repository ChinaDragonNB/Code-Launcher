export const standard = {
  theme: 'light',
  sync: false,
  language: 'zh-CN',
  region: 'system',
  uiFont: '',
  uiSize: 13,
  customUI: false,
  mono: 'JetBrains Mono',
  fontSize: 12,
  lineHeight: 1.5,
  ligatures: false,
  compact: false,
  guide: false,
  tight: false,
  showPath: false,
  tint: true,
  menuIcons: true,
  clock: false,
  metrics: true,
}
export type Preferences = typeof standard

export function loadPreferences(): Preferences {
  const theme = localStorage.getItem('theme') || 'light'
  const legacy = { ...standard, theme: theme === 'system' ? 'light' : theme, sync: theme === 'system' }
  try {
    return { ...legacy, ...JSON.parse(localStorage.getItem('appearance') || '{}') }
  } catch {
    return legacy
  }
}
export function locale(p: Preferences) {
  return p.language === 'system' ? (navigator.language.startsWith('zh') ? 'zh-CN' : 'en-US') : p.language
}
export function region(p: Preferences) {
  return p.region === 'system' ? navigator.language : p.region
}
export function face(name: string) {
  return name
    ? '"' + name.replace(/["\\]/g, '') + '", -apple-system, system-ui, sans-serif'
    : '-apple-system, system-ui, sans-serif'
}
export function decorate(p: Preferences, dark: boolean) {
  const root = document.documentElement
  root.lang = locale(p)
  root.dataset.theme = p.sync ? (dark ? 'dark' : 'light') : p.theme
  for (const key of ['compact', 'guide', 'tight', 'tint', 'menuIcons', 'clock'] as const)
    root.dataset[key] = String(p[key])
  root.style.setProperty('--ui-family', face(p.customUI ? p.uiFont : ''))
  root.style.setProperty('--ui-size', (p.customUI ? p.uiSize : 13) + 'px')
  root.style.setProperty('--mono', face(p.mono))
  root.style.setProperty('--log-size', p.fontSize + 'px')
  root.style.setProperty('--log-height', String(p.lineHeight))
  root.style.setProperty('--ligatures', p.ligatures ? 'normal' : 'none')
}
