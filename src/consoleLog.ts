import type { CSSProperties } from 'react'
import type { Line } from './model'

export type LogBatch = { lines: Line[]; first: number; seq: number; reset: boolean }
type Span = { text: string; style?: CSSProperties; className?: string }
export type ConsoleLine = Line & { spans?: Span[] }
type RGB = [number, number, number]
type Rendition = Pick<CSSProperties, 'fontWeight' | 'opacity' | 'fontStyle' | 'textDecoration'> & {
  color?: number | RGB
  backgroundColor?: number | RGB
}
export type ConsoleLog = { lines: ConsoleLine[]; out?: Rendition; err?: Rendition }

export const MAX_SPANS = 256
export const MAX_TOTAL_SPANS = 16_384

// The themed foreground palette is tuned for the panel, not for colored backgrounds.
const palette: RGB[] = [
  [17, 18, 20],
  [170, 0, 0],
  [0, 170, 0],
  [170, 85, 0],
  [0, 0, 170],
  [170, 0, 170],
  [0, 170, 170],
  [170, 170, 170],
  [85, 85, 85],
  [255, 85, 85],
  [85, 255, 85],
  [255, 255, 85],
  [85, 85, 255],
  [255, 85, 255],
  [85, 255, 255],
  [255, 255, 255],
]

function rgb(n: number | RGB): RGB {
  if (typeof n !== 'number') return n
  if (n < 16) return palette[n]
  if (n >= 232) {
    const value = 8 + (n - 232) * 10
    return [value, value, value]
  }
  const channel = (factor: number) => [0, 95, 135, 175, 215, 255][Math.floor((n - 16) / factor) % 6]
  return [channel(36), channel(6), channel(1)]
}

function contrast(background: RGB) {
  const [r, g, b] = background.map((v) => {
    const c = v / 255
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  })
  // Choose whichever of black and white has the higher contrast ratio.
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 ? '#000' : '#fff'
}

function displayStyle({ color, backgroundColor, ...attributes }: Rendition): CSSProperties {
  const style: CSSProperties = attributes
  if (backgroundColor !== undefined) {
    const background = rgb(backgroundColor)
    style.backgroundColor = 'rgb(' + background.join(', ') + ')'
    if (color === undefined) style.color = contrast(background)
  }
  if (color !== undefined) {
    style.color =
      backgroundColor === undefined && typeof color === 'number' && color < 16
        ? 'var(--ansi-' + color + ')'
        : 'rgb(' + rgb(color).join(', ') + ')'
  }
  return style
}

// Only interpret SGR presentation attributes. Never turn process output into markup.
function rendition(previous: Rendition, params: string) {
  let style = { ...previous }
  const codes = params.split(';').map(Number)
  for (let i = 0; i < codes.length; i++) {
    const code = codes[i]
    if (code === 0) style = {}
    else if (code === 1) style.fontWeight = 700
    else if (code === 2) style.opacity = 0.72
    else if (code === 3) style.fontStyle = 'italic'
    else if (code === 4) style.textDecoration = 'underline'
    else if (code === 9) style.textDecoration = 'line-through'
    else if (code === 22) {
      delete style.fontWeight
      delete style.opacity
    } else if (code === 23) delete style.fontStyle
    else if (code === 24 || code === 29) delete style.textDecoration
    else if (code === 39) delete style.color
    else if (code === 49) delete style.backgroundColor
    else if (code >= 30 && code <= 37) style.color = code - 30
    else if (code >= 40 && code <= 47) style.backgroundColor = code - 40
    else if (code >= 90 && code <= 97) style.color = code - 90 + 8
    else if (code >= 100 && code <= 107) style.backgroundColor = code - 100 + 8
    else if (code === 38 || code === 48) {
      const key = code === 38 ? 'color' : 'backgroundColor'
      const mode = codes[++i]
      if (mode === 5) {
        const index = codes[++i]
        if (index <= 255) style[key] = index
      } else if (mode === 2) {
        const [r, g, b] = codes.slice(i + 1, i + 4)
        if (r <= 255 && g <= 255 && b <= 255) style[key] = [r, g, b]
        i += 3
      }
    }
  }
  return style
}

// CSI (including an unfinished sequence at the end of a pipe read), OSC and controls.
// Keep tabs and newlines so banners and stack traces retain their indentation.
const control =
  /\x1b(?:\[([0-?]*)([ -/]*)([@-~]|$)|\][^\x07\x1b]*(?:\x07|\x1b\\)?|[@-Z\\-_])|[\x00-\x08\x0b-\x1f\x7f]/g

function sameStyle(a: CSSProperties, b: CSSProperties) {
  return (
    a.color === b.color &&
    a.backgroundColor === b.backgroundColor &&
    a.fontWeight === b.fontWeight &&
    a.opacity === b.opacity &&
    a.fontStyle === b.fontStyle &&
    a.textDecoration === b.textDecoration
  )
}

// Plain highlights share the same rendering budget as ANSI. Once a line
// falls back to text the view must not expand it into elements again.
function plainLog(line: Line, text: string): ConsoleLine {
  const parts = text.split(
    /(\b(?:INFO|WARN|ERROR|DEBUG|TRACE|SUCCESS|FAILURE)\b|https?:\/\/[^\s]+)/g,
    MAX_SPANS + 1,
  )
  if (parts.length <= 1 || parts.length > MAX_SPANS) return { ...line, text }
  const spans = parts.map((part, i) => {
    if (i % 2 === 0) return { text: part }
    return { text: part, className: part.startsWith('http') ? 'url' : part }
  })
  return { ...line, text, spans }
}

function decode(log: ConsoleLog, line: Line): ConsoleLine {
  const { stream, text } = line
  if (stream === 'command') {
    log.out = undefined
    log.err = undefined
  }
  if (stream !== 'out' && stream !== 'err') {
    return { ...line, text: text.replace(control, ''), en: line.en?.replace(control, '') }
  }

  let style = log[stream] ?? {}
  if (!text.includes('\x1b') && !Object.keys(style).length) return plainLog(line, text.replace(control, ''))
  let spans: Span[] | undefined = []
  let start = 0
  function emit(end: number) {
    if (!spans || end <= start) return
    const previous = spans.at(-1)
    const current = displayStyle(style)
    if (previous?.style && sameStyle(previous.style, current)) previous.text += text.slice(start, end)
    else if (spans.length < MAX_SPANS) spans.push({ text: text.slice(start, end), style: current })
    else spans = undefined
  }
  for (const match of text.matchAll(control)) {
    emit(match.index)
    if (match[3] === 'm' && !match[2] && /^[\d;]*$/.test(match[1])) style = rendition(style, match[1])
    start = match.index + match[0].length
  }
  emit(text.length)
  // A partial line will be sent again in full, including its escape sequences.
  if (!line.partial) log[stream] = style
  // Even on fallback, consume all SGR changes above for the next line.
  if (!spans) return { ...line, text: text.replace(control, '') }
  return { ...line, text: spans.map((s) => s.text).join(''), spans }
}

export function appendLogs(old: ConsoleLog, { lines: more, first, reset }: LogBatch): ConsoleLog {
  // If committed output was missed, the batch is a complete snapshot. Its
  // retained lines must be decoded from the same state as a reopened console.
  const streams = new Set(more.map((line) => line.stream))
  const log: ConsoleLog = reset ? { lines: [] } : { ...old }
  if (!reset)
    log.lines = old.lines.filter((line) => (line.partial ? !streams.has(line.stream) : line.seq >= first))
  // Keep recent output styled, even when a single poll fills the entire log.
  // Drop only decorations, never mutate lines held by the previous React state.
  let count = log.lines.reduce((sum, line) => sum + (line.spans?.length ?? 0), 0)
  let oldest = 0
  for (const line of more) {
    const next = decode(log, line)
    log.lines.push(next)
    count += next.spans?.length ?? 0
    while (count > MAX_TOTAL_SPANS) {
      const previous = log.lines[oldest]
      if (previous.spans) {
        count -= previous.spans.length
        log.lines[oldest] = { ...previous, spans: undefined }
      }
      oldest++
    }
  }
  return log
}
