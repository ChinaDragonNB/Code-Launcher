import assert from 'node:assert/strict'
import test from 'node:test'
import { appendLogs, MAX_SPANS, MAX_TOTAL_SPANS } from '../src/consoleLog.ts'

const line = (seq, text, stream = 'out', partial = false) => ({ seq, time: 0, text, stream, partial })
const batch = (lines, first = 1, reset = false) => ({ lines, first, reset, seq: lines.at(-1)?.seq ?? 0 })
const start = (...lines) => appendLogs({ lines: [] }, batch(lines))

test('Logback colors respect the original level, logger, spacing and reset', () => {
  const { lines } = start(
    line(1, '[main] \x1b[34mINFO \x1b[0;39m [] \x1b[36mdemo.App\x1b[0;39m - profile is active: "dev"'),
    line(2, '\x1b[31mWARN \x1b[0;39m - 启动自检'),
    line(3, '\tat demo.App.main(App.java:17)'),
    line(4, ''),
  )
  assert.equal(lines[0].text, '[main] INFO  [] demo.App - profile is active: "dev"')
  assert.deepEqual(
    lines[0].spans.map((s) => s.style.color),
    [undefined, 'var(--ansi-4)', undefined, 'var(--ansi-6)', undefined],
  )
  assert.equal(lines[1].spans[0].style.color, 'var(--ansi-1)')
  assert.equal(lines[2].text, '\tat demo.App.main(App.java:17)')
  assert.equal(lines[3].text, '')
})

test('style spans survive polling, stay on their own stream and reset on launch', () => {
  const previous = start(line(1, '\x1b[1;32mgreen'), line(2, 'error', 'err'))
  const { lines } = appendLogs(
    previous,
    batch([line(3, 'still green\x1b[22mnormal'), line(4, 'java -cp demo', 'command'), line(5, 'plain')]),
  )
  assert.equal(lines[1].spans, undefined)
  assert.deepEqual(lines[2].spans[0].style, { color: 'var(--ansi-2)', fontWeight: 700 })
  assert.deepEqual(lines[2].spans[1].style, { color: 'var(--ansi-2)' })
  assert.equal(lines[4].spans, undefined)
})

test('replace partial snapshots without leaking incomplete escapes or changing other streams', () => {
  const previous = start(
    line(1, 'start'),
    line(2, '\x1b[32m10%\x1b[3', 'out', true),
    line(3, 'err', 'err', true),
  )
  assert.equal(previous.lines[1].text, '10%')
  const next = appendLogs(previous, batch([line(4, 'done')], 4))
  assert.deepEqual(
    next.lines.map((l) => l.text),
    ['err', 'done'],
  )
  assert.equal(next.lines[1].spans, undefined)
})

test('a reset carried over from a redrawn progress frame also clears the next line', () => {
  const initial = start(line(1, '\x1b[31mred'), line(2, '\x1b[0m10%', 'out', true))
  const next = appendLogs(initial, batch([line(3, '\x1b[0m100%'), line(4, 'normal')]))
  assert.deepEqual(
    next.lines.map((l) => l.text),
    ['red', '100%', 'normal'],
  )
  assert.deepEqual(next.lines[1].spans[0].style, {})
  assert.equal(next.lines[2].spans, undefined)
})

test('a full snapshot removes progress even when its completion has already been evicted', () => {
  const previous = start(line(1, '10%', 'out', true))
  const errors = Array.from({ length: 3000 }, (_, i) => line(i + 3, 'warning', 'err'))
  const next = appendLogs(previous, batch(errors, 3, true))
  assert.equal(next.lines.length, 3000)
  assert.ok(next.lines.every((l) => !l.partial))
})

test('missing a reset resyncs both pipes, including a still pending older line', () => {
  const pending = line(1, 'pending', 'err', true)
  const previous = start(pending, line(2, '\x1b[31mred'))
  const retained = [pending, line(4, 'plain'), line(5, 'next')]
  const next = appendLogs(previous, batch(retained, 4, true))
  assert.deepEqual(next, start(...retained))
  assert.equal(next.lines[1].spans, undefined)
  assert.equal(previous.lines[1].spans[0].style.color, 'var(--ansi-1)')
})

test('color survives ordinary eviction and gaps caused by partial updates', () => {
  const previous = start(line(1, '\x1b[31mred'), line(2, '10%', 'out', true))
  const next = appendLogs(previous, batch([line(6, '100%')], 6))
  assert.equal(next.lines.length, 1)
  assert.equal(next.lines[0].spans[0].style.color, 'var(--ansi-1)')
})

test('background-only colors select contrasting ink and never overwrite the foreground state', () => {
  const { lines } = start(
    line(1, '\x1b[40mblack\x1b[107mwhite\x1b[49mdefault'),
    line(2, '\x1b[48;5;16mblack\x1b[48;2;254;254;254mwhite\x1b[0m'),
    line(3, '\x1b[30;107mblack on white\x1b[49mthemed black'),
  )
  assert.deepEqual(
    lines[0].spans.map((s) => s.style.color),
    ['#fff', '#000', undefined],
  )
  assert.deepEqual(
    lines[1].spans.map((s) => s.style.color),
    ['#fff', '#000'],
  )
  assert.equal(lines[2].spans[0].style.color, 'rgb(17, 18, 20)')
  assert.equal(lines[2].spans[1].style.color, 'var(--ansi-0)')
})

test('merge equivalent adjacent styles even on a 512 KiB line', () => {
  const repeats = 104857
  const { lines } = start(line(1, '\x1b[0m.'.repeat(repeats)))
  assert.equal(lines[0].spans.length, 1)
  assert.equal(lines[0].text, '.'.repeat(repeats))
})

test('excessive style changes fall back to full text without losing the next style', () => {
  const text = '\x1b[31m红\x1b[32m绿'.repeat(MAX_SPANS)
  const { lines } = start(line(1, text + '\x1b[34m'), line(2, 'blue'))
  assert.equal(lines[0].spans, undefined)
  assert.equal(lines[0].text, '红绿'.repeat(MAX_SPANS))
  assert.equal(lines[1].spans[0].style.color, 'var(--ansi-4)')
})

test('the whole console bounds styled spans and prioritizes recent output across polls', () => {
  const dense = '\x1b[31mx\x1b[32my'.repeat(MAX_SPANS / 2)
  const count = (log) => log.lines.reduce((n, l) => n + (l.spans?.length ?? 0), 0)
  const length = Math.ceil(MAX_TOTAL_SPANS / MAX_SPANS)
  const previous = start(...Array.from({ length }, (_, i) => line(i + 1, dense)))
  const next = appendLogs(previous, batch([line(length + 1, dense), line(length + 2, 'green')]))
  assert.ok(count(next) <= MAX_TOTAL_SPANS)
  assert.equal(next.lines.length, length + 2)
  assert.equal(next.lines[0].text, 'xy'.repeat(MAX_SPANS / 2))
  assert.equal(next.lines[0].spans, undefined)
  assert.equal(previous.lines[0].spans.length, MAX_SPANS)
  assert.equal(next.lines.at(-1).spans[0].style.color, 'var(--ansi-2)')
  const snapshot = start(...Array.from({ length: length * 3 }, (_, i) => line(i + 1, dense)))
  assert.ok(count(snapshot) <= MAX_TOTAL_SPANS)
  assert.equal(snapshot.lines.at(-1).spans.length, MAX_SPANS)
})

test('plain highlights share the budget and replacing a partial frees its spans', () => {
  const text = 'INFO https://example.com '.repeat(60)
  const length = Math.ceil(MAX_TOTAL_SPANS / 240)
  const log = start(...Array.from({ length }, (_, i) => line(i + 1, text, 'out', i === length - 1)))
  assert.equal(log.lines[0].spans, undefined)
  assert.equal(log.lines[0].text, text)
  assert.equal(log.lines.at(-1).spans[1].className, 'INFO')
  assert.equal(log.lines.at(-1).spans[3].className, 'url')
  const next = appendLogs(log, batch([line(length + 1, text)]))
  assert.equal(next.lines.length, length)
  assert.equal(next.lines[1].spans, log.lines[1].spans)
  assert.ok(next.lines.reduce((sum, l) => sum + (l.spans?.length ?? 0), 0) <= MAX_TOTAL_SPANS)
  const reset = appendLogs(next, batch([line(length + 2, 'WARN')], length + 2, true))
  assert.equal(reset.lines[0].spans[1].className, 'WARN')
})

test('ANSI extended colors render without passing through control characters or OSC targets', () => {
  const { lines } = start(
    line(1, '\x1b[38;5;196;48;2;1;2;3mColor\x1b[0m\x1b[K'),
    line(2, '\x1b]8;;https://example.com\x07<example>\x1b]8;;\x1b\\'),
    line(3, '\x1b[?25hplain\u0000'),
  )
  assert.deepEqual(lines[0].spans[0].style, { color: 'rgb(255, 0, 0)', backgroundColor: 'rgb(1, 2, 3)' })
  assert.deepEqual(
    lines.map((l) => l.text),
    ['Color', '<example>', 'plain'],
  )
})
