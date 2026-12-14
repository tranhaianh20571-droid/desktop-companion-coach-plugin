// Shared pieces for the review window: formatting, charts, evidence, empty states and the AI flow.
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { coachApi } from '@/shell/ipc'
import { modelErrorText } from './SettingsView'
import type { AiResult, AiTask, Evidence, Finding, Preview } from './types'
import emptyPeriod from './assets/empty-period.png'
import emptySkills from './assets/empty-skills.png'
import emptyTemplate from './assets/empty-template.png'
import whaleOffline from './assets/whale-offline.png'

export const num = new Intl.NumberFormat('zh-CN')
export const pct = (value: number) => `${Math.round(value * 100)}%`
export const dateTime = new Intl.DateTimeFormat('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' })
export const clock = new Intl.DateTimeFormat('zh-CN', { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
export const duration = (ms: number | null | undefined) => {
  if (ms == null || !Number.isFinite(ms)) return '—'
  if (ms < 60_000) return `${Math.round(ms / 1000)} 秒`
  if (ms < 3_600_000) return `${(ms / 60_000).toFixed(1)} 分钟`
  return `${(ms / 3_600_000).toFixed(1)} 小时`
}
export const shortDate = (date: string) => `${Number(date.slice(5, 7))}/${Number(date.slice(8, 10))}`
export const todayIso = () => {
  const now = new Date()
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`
}
export const formatSpan = (daily: { date: string }[]) =>
  daily.length ? `${shortDate(daily[0].date)}–${shortDate(daily[daily.length - 1].date)}` : '—'

export function tokenParts(value: number): { value: string; unit?: string } {
  if (value >= 1e8) return { value: (value / 1e8).toFixed(1).replace(/\.0$/, ''), unit: '亿' }
  if (value >= 1e4) return { value: (value / 1e4).toFixed(1).replace(/\.0$/, ''), unit: '万' }
  return { value: num.format(Math.round(value)) }
}

export function metricParts(metric: string): { value: string; unit?: string } {
  const percent = metric.match(/(-?\d+(?:\.\d+)?)\s*%/)
  if (percent) return { value: `${percent[1]}%` }
  const times = metric.match(/(\d+)\s*次/)
  if (times) return { value: times[1], unit: '次' }
  const first = metric.match(/(\d+(?:\.\d+)?)/)
  if (first) return { value: first[1] }
  return { value: metric.slice(0, 14) }
}

export const SEVERITY_LABEL: Record<string, string> = { high: '严重', medium: '注意', low: '提示', none: '—' }
const SEVERITY_RANK: Record<string, number> = { high: 0, medium: 1, low: 2, none: 3 }

export const bySeverity = (items: Finding[]) =>
  [...items].sort((a, b) => (SEVERITY_RANK[a.severity] ?? 9) - (SEVERITY_RANK[b.severity] ?? 9))

export const groupNameOf = (groups: { id: string; name: string }[], id: string) =>
  groups.find((group) => group.id === id)?.name ?? id

/** Threshold provenance labels. The habit itself has a source; only the number's pedigree varies. */
export const SOURCE_LABEL: Record<string, string> = {
  official_partial: '官方原则',
  upstream_default: '上游默认',
  upstream_changed: '上游改值',
  plugin_own: '插件自定',
  uncalibrated: '未校准',
}
export const SOURCE_HINT: Record<string, string> = {
  official_partial: '原则来自官方指南（如「纠正两次就写下来」），但具体门槛是本插件定的。',
  upstream_default: '阈值与上游 AI Engineering Coach 的默认值一致。上游没有解释为什么是这个数。',
  upstream_changed: '上游有默认值，本插件改过。改动是未校准的判断。',
  plugin_own: '上游没有这条规则，是本插件为 ZCode 新增的。门槛没有依据。',
  uncalibrated: '本插件新增的规则，门槛没有依据。',
}
/** Penalty per severity. Scores are a habit checklist, not a measurement; compare only against yourself. */
export const SEVERITY_PENALTY: Record<string, number> = { high: 12, medium: 7, low: 3 }

export const str = (value: unknown) => typeof value === 'string' ? value : ''
export const list = (value: unknown): unknown[] => Array.isArray(value) ? value : []
export const obj = (value: unknown): Record<string, unknown> => value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}

/* ---------- icons (1.7px single line, currentColor) ---------- */

const ICON_PATHS = {
  refresh: <><path d="M20 11a8 8 0 1 0-2.34 5.66" /><path d="M20 4v7h-7" /></>,
  sliders: <><path d="M4 7h9M17 7h3M4 17h3M11 17h9" /><circle cx="15" cy="7" r="2" /><circle cx="9" cy="17" r="2" /></>,
  chev: <path d="m9 6 6 6-6 6" />,
  help: <><circle cx="12" cy="12" r="9" /><path d="M9.6 9.4a2.5 2.5 0 1 1 3.6 2.3c-.7.3-1.2.9-1.2 1.6v.4" /><path d="M12 17h.01" /></>,
  spark: <><path d="M12 3.5l1.9 5 5.1 1.9-5.1 1.9-1.9 5-1.9-5-5.1-1.9 5.1-1.9z" /><path d="M19 15.5l.7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7z" /></>,
  arrow: <><path d="M5 12h14M13 6l6 6-6 6" /></>,
  copy: <><rect x="8" y="8" width="12" height="12" rx="2" /><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" /></>,
  layers: <><path d="m12 4 8 4-8 4-8-4z" /><path d="m4 12 8 4 8-4" /><path d="m4 16 8 4 8-4" /></>,
  compress: <><path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" /></>,
  cut: <><circle cx="6" cy="6" r="2.2" /><circle cx="6" cy="18" r="2.2" /><path d="M7.8 7.8 19 19M19 5 7.8 16.2" /></>,
  pause: <><path d="M9 6v12M15 6v12" /></>,
  alert: <><path d="M12 4l9 16H3z" /><path d="M12 10v4M12 17h.01" /></>,
  folder: <path d="M3.5 7.5a2 2 0 0 1 2-2h3.6l2 2h7.4a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" />,
  check: <path d="m5 12 4.5 4.5L19 7" />,
  x: <path d="M6 6l12 12M18 6 6 18" />,
  menu: <path d="M4 7h16M4 12h16M4 17h10" />,
  eyeOff: <><path d="m3 3 18 18M9.9 5.3A10.8 10.8 0 0 1 12 5c5.7 0 9.5 7 9.5 7s-.8 1.5-2.2 3M6.1 6.1C3.8 8.2 2.5 12 2.5 12s3.8 7 9.5 7c1.8 0 3.4-.7 4.8-1.6" /><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2" /></>,
} as const

export type IconName = keyof typeof ICON_PATHS

export function Icon({ name, className }: { name: IconName; className?: string }) {
  return <svg className={`coach-icon${className ? ` ${className}` : ''}`} viewBox="0 0 24 24" aria-hidden="true">{ICON_PATHS[name]}</svg>
}

/* ---------- simple building blocks ---------- */

export function Stat({ label, value, unit, hint, tone }: { label: string; value: ReactNode; unit?: string; hint?: string; tone?: 'key' }) {
  return <div className={`coach-stat${tone === 'key' ? ' coach-stat--key' : ''}`} title={hint}>
    <div className="coach-stat-v">{value}{unit && <small>{unit}</small>}</div>
    <div className="coach-stat-k">{label}</div>
    {hint && <div className="coach-stat-h">{hint}</div>}
  </div>
}

/** Shows where a rule's threshold came from. Soft-bordered when the number has no real backing. */
export function SourceTag({ source, className = '' }: { source: string; className?: string }) {
  const soft = source === 'uncalibrated' || source === 'plugin_own' || source === 'upstream_changed'
  return <span className={`coach-src${soft ? ' coach-src--soft' : ''} ${className}`.trim()} title={SOURCE_HINT[source]}>{SOURCE_LABEL[source] ?? source}</span>
}

export function SectionHead({ title, aside, children }: { title: string; aside?: ReactNode; children?: ReactNode }) {
  return <div className="coach-sec-head">
    <h2>{title}</h2>
    {(aside || children) && <div className="coach-sec-tools">
      {aside && <span className="coach-aside">{aside}</span>}
      {children}
    </div>}
  </div>
}

export interface HBarItem { label: string; value: number; display?: string; tone?: 'soft' | 'warn' | 'ink' }

export function HBars({ items, max, label }: { items: HBarItem[]; max?: number; label?: string }) {
  const top = max ?? Math.max(1, ...items.map((item) => item.value))
  return <div className="coach-hbars" aria-label={label}>
    {items.map((item, index) => <div className="coach-hbar" key={`${item.label}-${index}`}>
      <span className="coach-hbar-n" title={item.label}>{item.label}</span>
      <span className="coach-hbar-tr"><span className={`coach-hbar-fl ${item.tone ?? ''}`} style={{ width: `${item.value ? Math.max(1.5, item.value / top * 100) : 0}%`, animationDelay: `${index * 45}ms` }} /></span>
      <span className="coach-hbar-val num">{item.display ?? num.format(item.value)}</span>
    </div>)}
  </div>
}

export function Ring({ label, value, low, note }: { label: string; value: number; low?: boolean; note?: string }) {
  const percent = Math.max(0, Math.min(100, Math.round(value)))
  return <span className={`coach-ring${low ? ' coach-ring--low' : ''}`} role="img" aria-label={`${label} ${percent}%`}>
    <span className="coach-ring-dial">
      <svg viewBox="0 0 64 64" aria-hidden="true">
        <circle className="coach-ring-tr" cx="32" cy="32" r="27" />
        <circle className="coach-ring-v" pathLength="100" cx="32" cy="32" r="27" strokeDasharray="100" strokeDashoffset={100 - percent} />
      </svg>
      <b>{percent}%</b>
    </span>
    <span className="coach-ring-k">{label}</span>
    {note && <span className="coach-ring-note">{note}</span>}
  </span>
}

export interface StackSegment { label: string; value: number; tone: 's1' | 's2' | 's3'; hint?: string }

export function StackBar({ segments, label }: { segments: StackSegment[]; label: string }) {
  const total = segments.reduce((sum, segment) => sum + segment.value, 0)
  if (!total) return null
  return <div className="coach-stack" role="img" aria-label={label}>
    {segments.filter((segment) => segment.value > 0).map((segment) => <div
      key={segment.label}
      className={`coach-stack-${segment.tone}`}
      title={segment.hint}
      style={{ flexGrow: segment.value, flexBasis: 0 }}
    >{segment.label}</div>)}
  </div>
}

export function DailyChart({ daily }: { daily: { date: string; sessions: number }[] }) {
  const n = daily.length
  const max = Math.max(0, ...daily.map((day) => day.sessions))
  const top = Math.max(1, Math.ceil(max * 1.08))
  const maxIndex = daily.map((day) => day.sessions).lastIndexOf(max)
  const today = todayIso()
  const summary = daily.map((day) => `${shortDate(day.date)} ${day.sessions} 次`).join('，')
  return <div
    className="coach-chart"
    role="img"
    aria-label={`每日会话数：${summary}`}
    style={{ gridTemplateColumns: `repeat(${n}, minmax(0, 1fr))`, gap: n > 7 ? 3 : 14, height: 132 }}
  >
    {daily.map((day, index) => {
      const isToday = day.date === today
      const showValue = n <= 7 || index === n - 1 || index === maxIndex
      const showDate = n <= 7 || index === n - 1 || (n - 1 - index) % 7 === 0
      return <div key={day.date} className={`coach-col${isToday ? ' coach-col--today' : ''}`}>
        <span className={`coach-col-v num${showValue ? '' : ' hide'}`}>{day.sessions}</span>
        <span className={`coach-col-b${day.sessions ? '' : ' zero'}`} style={{ height: day.sessions ? `${day.sessions / top * 100}%` : undefined, animationDelay: `${index * 35}ms` }} />
        <span className={`coach-col-d${showDate ? '' : ' hide'}`}>{isToday ? '今天' : shortDate(day.date)}</span>
      </div>
    })}
  </div>
}

const HOUR_LABELS = ['0', '6', '12', '18']
const WEEK_LABELS = ['一', '二', '三', '四', '五', '六', '日']

export function HourChart({ hours }: { hours: number[] }) {
  const max = Math.max(1, ...hours)
  const total = hours.reduce((sum, value) => sum + value, 0)
  return <>
    <div className="coach-hours" role="img" aria-label={`24 小时提示分布，共 ${total} 条；22 点到次日 6 点用深色`}>
      {hours.map((value, hour) => <span
        key={hour}
        className={`coach-hour${hour >= 22 || hour < 6 ? ' coach-hour--night' : ''}`}
        title={`${hour}:00 · ${value} 条`}
      ><i style={{ height: `${value / max * 100}%`, animationDelay: `${hour * 10}ms` }} /></span>)}
    </div>
    <div className="coach-hour-axis" aria-hidden="true">
      {HOUR_LABELS.map((label, index) => <span key={label} style={{ gridColumn: index * 6 + 1 }}>{label}</span>)}
    </div>
  </>
}

export function WeekChart({ weekdays }: { weekdays: number[] }) {
  const max = Math.max(1, ...weekdays)
  const total = weekdays.reduce((sum, value) => sum + value, 0)
  return <div className="coach-weeks" role="img" aria-label={`按星期的提示数，共 ${total} 条`}>
    {weekdays.map((value, index) => <span key={WEEK_LABELS[index]} className={`coach-wk${index >= 5 ? ' coach-wk--we' : ''}`} title={`周${WEEK_LABELS[index]} · ${value} 条`}>
      <b className="coach-wk-v num">{value}</b>
      <span className="coach-wk-slot"><i style={{ height: `${value / max * 100}%`, animationDelay: `${index * 40}ms` }} /></span>
      <span className="coach-wk-d">{WEEK_LABELS[index]}</span>
    </span>)}
  </div>
}

export function Meter({ value, max, label }: { value: number; max: number; label: string }) {
  const width = max > 0 ? Math.max(value > 0 ? 1.5 : 0, value / max * 100) : 0
  return <span className="coach-meter" role="img" aria-label={label}><i style={{ width: `${Math.min(100, width)}%` }} /></span>
}

/* ---------- empty states ---------- */

const EMPTY_IMAGES = { period: emptyPeriod, skills: emptySkills, template: emptyTemplate }

export function EmptyState({ kind, title, description, inline, testId, children }: {
  kind: keyof typeof EMPTY_IMAGES
  title: ReactNode
  description?: ReactNode
  inline?: boolean
  testId?: string
  children?: ReactNode
}) {
  return <div className={`coach-empty${inline ? ' coach-empty--inline' : ''}`} role="status">
    <img src={EMPTY_IMAGES[kind]} alt="" data-testid={testId ?? `empty-${kind}`} />
    <h2>{title}</h2>
    {description && <p>{description}</p>}
    {children}
  </div>
}

export function AiOfflineHint({ onConfigure }: { onConfigure: () => void }) {
  return <div className="coach-offline">
    <img src={whaleOffline} alt="" data-testid="whale-offline" />
    <div>
      <strong>AI 功能需要先配置模型</strong>
      <p>为什么？、AI 点评、出题会用到；发送前都会先给你看要发送的内容。</p>
    </div>
    <button type="button" className="coach-btn coach-btn--solid" onClick={onConfigure}>配置模型</button>
  </div>
}

/* ---------- evidence ---------- */

export function EvidenceList({ items, onOpen }: { items: Evidence[]; onOpen?: (item: Evidence) => void }) {
  if (!items.length) return null
  return <ul className="coach-evidence">
    {items.map((item, index) => <li key={`${item.conversation}-${item.at}-${index}`}>
      <div className="coach-evidence-meta">
        {onOpen
          ? <button type="button" className="coach-link" onClick={() => onOpen(item)}>{item.title}</button>
          : <span>{item.title}</span>}
        <time dateTime={new Date(item.at).toISOString()}>{dateTime.format(item.at)}</time>
      </div>
      <q>{item.excerpt}</q>
    </li>)}
  </ul>
}

/* ---------- AI flow ---------- */

export const aiErrorText = (error: unknown) => {
  switch (error) {
    case 'preview_expired': return '预览已过期，请重新发起。'
    case 'invalid_request': return '这个范围没有可分析的内容。'
    case 'bad_model_reply': return '模型的回复格式不对，请重试或换一个模型。'
    case 'invalid_conversation': return '找不到这条对话，请刷新后重试。'
    case 'database_busy': return 'ZCode 会话库正忙，请稍后再试。'
    default: return modelErrorText(error)
  }
}

type Flow =
  | { stage: 'idle' }
  | { stage: 'preparing'; task: AiTask }
  | { stage: 'preview'; preview: Preview; keep: Set<string> }
  | { stage: 'sending' }
  | { stage: 'done'; result: AiResult }
  | { stage: 'error'; message: string }

/** Prepare → (preview and confirm) → send. Discards server-side previews it abandons. */
export function useAi() {
  const [flow, setFlow] = useState<Flow>({ stage: 'idle' })
  const pending = useRef<string | null>(null)
  const generation = useRef(0)

  const send = async (preview: Preview, keep: string[]) => {
    const run = ++generation.current
    pending.current = null
    setFlow({ stage: 'sending' })
    try {
      const result = await coachApi.send(preview.id, keep)
      if (run === generation.current) setFlow({ stage: 'done', result })
    } catch (err) {
      if (run === generation.current) setFlow({ stage: 'error', message: aiErrorText(err) })
    }
  }

  const start = async (task: AiTask) => {
    const run = ++generation.current
    if (pending.current) void coachApi.discard(pending.current).catch(() => {})
    pending.current = null
    setFlow({ stage: 'preparing', task })
    try {
      const preview = await coachApi.prepare(task)
      if (run !== generation.current) { void coachApi.discard(preview.id).catch(() => {}); return }
      pending.current = preview.id
      const all = preview.sections.map((section) => section.id)
      if (!preview.needsConfirm) { await send(preview, all); return }
      setFlow({ stage: 'preview', preview, keep: new Set(all) })
    } catch (err) {
      if (run === generation.current) setFlow({ stage: 'error', message: aiErrorText(err) })
    }
  }

  const cancel = () => {
    generation.current++
    if (pending.current) void coachApi.discard(pending.current).catch(() => {})
    pending.current = null
    setFlow({ stage: 'idle' })
  }

  useEffect(() => () => { if (pending.current) void coachApi.discard(pending.current).catch(() => {}) }, [])

  const toggle = (id: string) => setFlow((current) => {
    if (current.stage !== 'preview') return current
    const keep = new Set(current.keep)
    if (keep.has(id)) keep.delete(id); else keep.add(id)
    return { ...current, keep }
  })

  return { flow, start, cancel, toggle, confirm: () => { if (flow.stage === 'preview') void send(flow.preview, [...flow.keep]) } }
}

export function PreviewDialog({ ai }: { ai: ReturnType<typeof useAi> }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const open = ai.flow.stage === 'preview'
  useEffect(() => {
    const node = dialog.current
    if (!node) return
    if (open && !node.open) { if (typeof node.showModal === 'function') node.showModal(); else node.setAttribute('open', '') }
    if (!open && node.open) { if (typeof node.close === 'function') node.close(); else node.removeAttribute('open') }
  }, [open])
  if (ai.flow.stage !== 'preview') return <dialog ref={dialog} className="coach-preview" />
  const { preview, keep } = ai.flow
  const kept = preview.sections.filter((section) => !section.removable || keep.has(section.id))
  const chars = kept.reduce((sum, section) => sum + section.text.length, 0)
  return <dialog ref={dialog} className="coach-preview" aria-labelledby="coach-preview-title" onCancel={(event) => { event.preventDefault(); ai.cancel() }}>
    <header>
      <h2 id="coach-preview-title">确认发送给模型</h2>
      <p>将发送到 <strong>{preview.host}</strong>（{preview.model}），约 {num.format(chars)} 字。取消勾选的片段不会发送。</p>
    </header>
    <ul>
      {preview.sections.map((section) => <li key={section.id}>
        <label>
          <input type="checkbox" checked={!section.removable || keep.has(section.id)} disabled={!section.removable} onChange={() => ai.toggle(section.id)} />
          <span>{section.label}{!section.removable && <small>（必需）</small>}</span>
        </label>
        <pre>{section.text}</pre>
      </li>)}
    </ul>
    <footer>
      <button type="button" className="coach-btn" onClick={ai.cancel}>取消</button>
      <button type="button" className="coach-btn coach-btn--solid" disabled={!kept.length} onClick={ai.confirm}>发送</button>
    </footer>
  </dialog>
}

export function AiStatus({ ai, idle, children }: { ai: ReturnType<typeof useAi>; idle?: ReactNode; children: (result: AiResult) => ReactNode }) {
  const { flow } = ai
  if (flow.stage === 'idle') return <>{idle}</>
  if (flow.stage === 'preparing') return <p className="coach-state" role="status">正在整理要发送的内容…</p>
  if (flow.stage === 'preview') return <p className="coach-state" role="status">请在弹出的窗口中确认要发送的内容。</p>
  if (flow.stage === 'sending') return <p className="coach-state" role="status">模型正在分析…</p>
  if (flow.stage === 'error') return <div className="coach-state coach-state--error" role="alert">
    <p>{flow.message}</p>
    <button type="button" className="coach-btn" onClick={ai.cancel}>关闭</button>
  </div>
  return <>{children(flow.result)}</>
}

export function ExplainResult({ result }: { result: AiResult }) {
  const data = result.data
  return <div className="coach-ai-result">
    {str(data.why) && <p>{str(data.why)}</p>}
    {str(data.impact) && <p><strong>影响：</strong>{str(data.impact)}</p>}
    {list(data.howTo).length > 0 && <ol>{list(data.howTo).map((step, index) => <li key={index}>{str(step)}</li>)}</ol>}
    {str(data.example) && <div className="coach-example"><span>示范</span><pre>{str(data.example)}</pre></div>}
  </div>
}

/* ---------- clipboard ---------- */

export async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch { /* fall through to the legacy path */ }
  try {
    const area = document.createElement('textarea')
    area.value = text
    area.style.position = 'fixed'
    area.style.opacity = '0'
    document.body.appendChild(area)
    area.select()
    const ok = document.execCommand('copy')
    area.remove()
    return ok
  } catch {
    return false
  }
}
