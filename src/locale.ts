export function t(
  zh: string,
  en: string,
  language = typeof document !== 'undefined' ? document.documentElement.lang : 'zh-CN',
): string {
  return language.startsWith('en') ? en : zh
}

export interface NativeMessage {
  text: string
  en?: string
}

export function localize(message: NativeMessage, language?: string): string {
  return t(message.text, message.en ?? message.text, language)
}
