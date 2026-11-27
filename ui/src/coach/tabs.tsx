// Tab panels of the review window. Each one renders a slice of CoachInsights.
import { useEffect, useMemo, useState } from 'react'
import { coachApi } from '@/shell/ipc'
import {
  AiOfflineHint, AiStatus, DailyChart, EmptyState, EvidenceList, ExplainResult, HBars, HourChart, Icon,
  Meter, PreviewDialog, Ring, SectionHead, StackBar, Stat, WeekChart, bySeverity, clock, copyText,
  dateTime, duration, groupNameOf, list, metricParts, num, obj, pct, str, tokenParts, useAi,
  type HBarItem,
} from './shared'
import type { CoachDays, CoachInsights, CoachSnapshot, Evidence, Finding, Template, TemplateInput } from './types'

export interface TabProps {
  data: CoachInsights
  days: CoachDays
  project: string | null
  aiReady: boolean
  onOpen: (item: Evidence) => void
  onSaveTemplate: (input: TemplateInput) => Promise<void>
  onConfigure: () => void
  onToast: (message: string) => void
}

const TIER: Record<string, string> = {
  insufficient: '样本不足（至少 50 条提示）',
  'little-inquiry': '几乎只执行，很少提问',
  'execution-heavy': '偏执行',
  balanced: '提问与执行均衡',
  'inquiry-heavy': '偏提问',
  'little-execution': '几乎只提问',
}

const STATUS_LABEL: Record<string, string> = { passed: '通过', insufficient: '样本不足', unsupported: '无法评估' }
const STATUS_TONE: Record<string, string> = { passed: 'ok', insufficient: 'na', unsupported: 'na' }

const weakest = (groups: CoachInsights['groups']) => {
  const evaluated = groups.filter((group) => group.evaluated > 0)
  return evaluated.length ? evaluated.reduce((low, group) => group.score < low.score ? group : low) : undefined
}

/* ================= 概览 ================= */

interface OverviewProps {
  snapshot: CoachSnapshot
  data?: CoachInsights
  days: CoachDays
  project: string | null
  aiReady: boolean
  onConfigure: () => void
  onToast: (message: string) => void
  onGoDiagnosis: (group: string | null) => void
  onFocusFinding: (id: string) => void
}

export function OverviewTab({ snapshot, data, days, project, aiReady, onConfigure, onToast, onGoDiagnosis, onFocusFinding }: OverviewProps) {
  const ai = useAi()
  const evaluated = data?.groups.filter((group) => group.evaluated > 0) ?? []
  const score = evaluated.length ? Math.round(evaluated.reduce((sum, group) => sum + group.score, 0) / evaluated.length) : null
  const weak = data ? weakest(data.groups) : undefined
  const triggered = data ? bySeverity(data.findings.filter((finding) => finding.status === 'triggered')) : []
  const top = triggered[0]
  const rest = triggered.slice(1, 4)
  const groupName = (id: string) => data ? groupNameOf(data.groups, id) : id
  const topFigure = top ? metricParts(top.metric) : undefined
  const explain = () => {
    if (top) void ai.start({ kind: 'explain', days, project, conversation: null, rule: top.id })
  }
  const copyFix = async () => {
    if (!top) return
    const ok = await copyText(top.example ?? top.fix)
    onToast(ok ? '已复制改法。' : '复制失败，请手动选择。')
  }

  return <div className="coach-page">
    <section className="coach-band" aria-label="成绩带">
      <div className="coach-band-top">
        <div className="coach-score" role="group" aria-label={score == null ? '综合分暂无可评估分组' : `综合分 ${score} 分，五组平均`}>
          <div className="coach-score-k">综合分 <span className="coach-chip coach-chip--na">五组平均</span></div>
          <div className="coach-score-v">
            <span className="coach-score-big num">{score ?? '—'}</span>
            <span className="coach-score-of num">/100</span>
          </div>
          <div className="coach-score-note">
            {weak ? <>最弱一组：{weak.name} <b className="num">{weak.score}</b></> : '暂无可评估的分组'}
          </div>
        </div>
        <div>
          <div className="coach-chart-head">
            <span className="t">每日会话</span>
            <span className="coach-aside"><b className="num">{num.format(snapshot.totalSessions)}</b> 次 · 会话数</span>
          </div>
          <DailyChart daily={snapshot.daily} />
        </div>
      </div>
      {data && <>
        <div className="coach-seg-legend"><span className="t">五组习惯</span><span className="coach-aside">点组看诊断</span></div>
        <div className="coach-segs" role="group" aria-label="五组习惯评分">
          {data.groups.map((group) => <button
            key={group.id}
            type="button"
            className={`coach-segb${weak?.id === group.id ? ' coach-segb--weak' : ''}`}
            aria-label={`${group.name} ${group.evaluated ? `${group.score} 分` : '暂无可评项'}，点击筛选`}
            onClick={() => onGoDiagnosis(group.id)}
          >
            <span className="coach-seg-top">
              <span className="coach-seg-name">{group.name}</span>
              <span className="coach-seg-score num">{group.evaluated ? group.score : '—'}</span>
            </span>
            <span className="coach-seg-track"><span className="coach-seg-fill" style={{ width: `${group.evaluated ? group.score : 0}%` }} /></span>
            <span className="coach-seg-foot">{group.evaluated ? `${group.triggered}/${group.evaluated} 项触发` : '无可评项'}</span>
          </button>)}
        </div>
      </>}
    </section>

    <div className="coach-pad">
      {!data && <p className="coach-state" role="status">正在计算习惯评分…</p>}
      {data && !top && <EmptyState kind="skills" inline testId="empty-skills-inline" title="本期没有需要改的条目" description="触发的规则为零，保持现在的写法。" />}
      {top && <section className="coach-next" aria-label="下一步要改">
        <div className="coach-next-metric">
          <span className="coach-chip coach-chip--coral">下一步要改</span>
          <div className="coach-next-big num">{topFigure?.value}{topFigure?.unit && <small>{topFigure.unit}</small>}</div>
          <div className="coach-next-k">{top.metric}</div>
        </div>
        <div className="coach-next-body">
          <div className="coach-next-kicker">{groupName(top.group)} · {top.severity === 'high' ? '严重' : top.severity === 'medium' ? '注意' : '提示'}</div>
          <h2>{top.title}</h2>
          <p className="coach-next-fix">{top.fix}</p>
          {top.example && <div className="coach-example coach-next-example"><span>示范</span><pre>{top.example}</pre></div>}
          <div className="coach-next-actions">
            <button type="button" className="coach-btn" disabled={!aiReady} title={aiReady ? undefined : '先在模型设置里配置模型'} onClick={explain}>
              <Icon name="help" />为什么？
            </button>
            <button type="button" className="coach-btn" onClick={() => { void copyFix() }}><Icon name="copy" />复制改法</button>
            <button type="button" className="coach-btn" onClick={() => onFocusFinding(top.id)}><Icon name="arrow" />看诊断</button>
          </div>
          {!aiReady && <AiOfflineHint onConfigure={onConfigure} />}
          {ai.flow.stage !== 'idle' && <div className="coach-ai-panel">
            <AiStatus ai={ai}>{(result) => <ExplainResult result={result} />}</AiStatus>
          </div>}
        </div>
      </section>}
      {rest.length > 0 && <section className="coach-sec coach-after-next" aria-label="还要留意">
        <SectionHead title="还要留意" aside="其余触发项">
          <button type="button" className="coach-link" onClick={() => onGoDiagnosis(null)}>全部诊断 <Icon name="arrow" /></button>
        </SectionHead>
        <div className="coach-watch">
          {rest.map((finding) => {
            const figure = metricParts(finding.metric)
            return <button key={finding.id} type="button" className="coach-watch-row" onClick={() => onFocusFinding(finding.id)} title={finding.fix}>
              <span className={`coach-sevdot coach-sevdot--${finding.severity}`} />
              <span className="coach-watch-body">
                <span className="t">{finding.title}</span>
                <span className="s">{groupName(finding.group)} · {finding.severity === 'high' ? '严重' : finding.severity === 'medium' ? '注意' : '提示'}</span>
              </span>
              <span className="coach-watch-m num">{figure.value}{figure.unit && <em>{figure.unit}</em>}</span>
            </button>
          })}
        </div>
      </section>}
    </div>
    <PreviewDialog ai={ai} />
  </div>
}

/* ================= 习惯诊断 ================= */

export function DiagnosisTab({ data, days, project, aiReady, onOpen, onConfigure, filter, onFilter, focusFinding }: TabProps & {
  filter: string | null
  onFilter: (group: string | null) => void
  focusFinding: string | null
}) {
  const ai = useAi()
  const [explaining, setExplaining] = useState<Finding | null>(null)
  const triggered = bySeverity(data.findings.filter((finding) => finding.status === 'triggered'))
  const shown = filter ? triggered.filter((finding) => finding.group === filter) : triggered
  const others = data.findings.filter((finding) => finding.status !== 'triggered' && (!filter || finding.group === filter))
  const weak = weakest(data.groups)
  const totalTriggered = data.groups.reduce((sum, group) => sum + group.triggered, 0)
  const totalEvaluated = data.groups.reduce((sum, group) => sum + group.evaluated, 0)
  const groupName = (id: string) => groupNameOf(data.groups, id)
  const statusCounts = {
    passed: data.findings.filter((finding) => finding.status === 'passed').length,
    insufficient: data.findings.filter((finding) => finding.status === 'insufficient').length,
    unsupported: data.findings.filter((finding) => finding.status === 'unsupported').length,
  }
  const explain = (finding: Finding) => {
    setExplaining(finding)
    void ai.start({ kind: 'explain', days, project, conversation: data.conversation, rule: finding.id })
  }

  useEffect(() => {
    if (!focusFinding) return
    const element = document.getElementById(`coach-finding-${focusFinding}`)
    if (!element) return
    element.setAttribute('open', '')
    if (typeof element.scrollIntoView === 'function') {
      const reduce = typeof window.matchMedia === 'function' && window.matchMedia('(prefers-reduced-motion: reduce)').matches
      element.scrollIntoView({ block: 'start', behavior: reduce ? 'auto' : 'smooth' })
    }
  }, [focusFinding])

  return <div className="coach-pad">
    <section className="coach-sec">
      <SectionHead title="五组评分" aside="点组筛选">
        <span className="coach-badge-count num">{totalTriggered}<em>/{totalEvaluated}</em></span>
      </SectionHead>
      <div className="coach-groups">
        {data.groups.map((group) => <button
          key={group.id}
          type="button"
          className={`coach-grp${weak?.id === group.id ? ' coach-grp--weak' : ''}`}
          aria-pressed={filter === group.id}
          title={`${group.triggered}/${group.evaluated} 项触发`}
          onClick={() => onFilter(filter === group.id ? null : group.id)}
        >
          <span className="n">{group.name}</span>
          <span className="tr"><span className="fl" style={{ width: `${group.evaluated ? group.score : 0}%` }} /></span>
          <span className="sc num">{group.evaluated ? group.score : '—'}</span>
        </button>)}
      </div>
    </section>

    {!aiReady && <AiOfflineHint onConfigure={onConfigure} />}

    <section className="coach-sec">
      <SectionHead title={filter ? `${groupName(filter)}的问题` : '需要处理的问题'}>
        {filter && <button type="button" className="coach-link" onClick={() => onFilter(null)}>显示全部</button>}
      </SectionHead>
      {shown.length === 0
        ? <EmptyState kind="skills" inline testId="empty-skills-inline" title={filter ? '这一组没有需要处理的问题' : '这个范围内没有触发任何规则'} description={filter ? '这一组在本期没有触发条目。' : '所有规则都通过，或者样本还不足。'} />
        : <div className="coach-issues">
          {shown.map((finding) => {
            const figure = metricParts(finding.metric)
            return <details className={`coach-diag-issue${finding.id === triggered[0]?.id ? ' coach-diag-issue--first' : ''}`} id={`coach-finding-${finding.id}`} key={finding.id}>
              <summary>
                <span className={`coach-sevdot coach-sevdot--${finding.severity}`} role="img" aria-label={finding.severity === 'high' ? '严重' : finding.severity === 'medium' ? '注意' : '提示'} />
                <span className="g">{groupName(finding.group)}</span>
                <span className="t">{finding.title}</span>
                <span className="m num">{figure.value}{figure.unit && <small>{figure.unit}</small>}</span>
                <Icon name="chev" />
              </summary>
              <div className="coach-diag-body">
                <p className="coach-fix-line"><span className="k">改法</span>{finding.fix}</p>
                <details className="coach-sub">
                  <summary><Icon name="chev" />详情 · 判定与证据</summary>
                  <div className="coach-sub-body">
                    <dl className="coach-facts">
                      <dt>判定</dt><dd>{finding.threshold}</dd>
                      <dt>本次</dt><dd>{finding.metric}</dd>
                      {finding.example && <><dt>示范</dt><dd><div className="coach-example"><pre>{finding.example}</pre></div></dd></>}
                    </dl>
                    <EvidenceList items={finding.evidence} onOpen={onOpen} />
                  </div>
                </details>
                <div className="coach-actions">
                  <button type="button" className="coach-btn" disabled={!aiReady} title={aiReady ? undefined : '先在模型设置里配置模型'} onClick={() => explain(finding)}>
                    <Icon name="help" />为什么？
                  </button>
                </div>
                {explaining?.id === finding.id && ai.flow.stage !== 'idle' && <section className="coach-ai-panel" aria-live="polite">
                  <header>
                    <h2>AI 点评「{finding.title}」</h2>
                    <button type="button" className="coach-link" onClick={() => { ai.cancel(); setExplaining(null) }}>收起</button>
                  </header>
                  <AiStatus ai={ai}>{(result) => <ExplainResult result={result} />}</AiStatus>
                </section>}
              </div>
            </details>
          })}
        </div>}
      <details className="coach-fold">
        <summary>
          <Icon name="chev" />未触发规则
          <span className="coach-chip coach-chip--ok">通过 {statusCounts.passed}</span>
          <span className="coach-chip coach-chip--na">样本不足 {statusCounts.insufficient}</span>
          <span className="coach-chip coach-chip--na">无法评估 {statusCounts.unsupported}</span>
        </summary>
        <div className="coach-fold-body">
          {others.length === 0
            ? <p className="coach-muted">这一组没有其他规则。</p>
            : others.map((finding) => <div className="coach-rule" key={finding.id}>
              <span>{finding.title}</span>
              <span className="g">{groupName(finding.group)}</span>
              <span className={`coach-chip coach-chip--${STATUS_TONE[finding.status] ?? 'na'}`}>{STATUS_LABEL[finding.status] ?? '无法评估'}</span>
            </div>)}
        </div>
      </details>
    </section>
    <PreviewDialog ai={ai} />
  </div>
}

/* ================= 提示词 ================= */

const BUCKET_LABEL: Record<string, string> = {
  '<30': '少于 30',
  '30–99': '30–99',
  '100–299': '100–299',
  '300–799': '300–799',
  '≥800': '800 以上',
}

export function PromptsTab({ data }: TabProps) {
  const prompts = data.prompts
  const curiosity = prompts.curiosity
  const shortPercent = pct(prompts.shortRate)
  const example = data.findings.find((finding) => finding.id === 'no-spec-structure' || finding.id === 'lazy-prompting')?.example
  return <div className="coach-pad">
    <section className="coach-sec">
      <SectionHead title="长度分布" aside={<><b className="num">{num.format(prompts.count)}</b> 条 · 过短 <b className="num">{shortPercent}</b></>} />
      <HBars items={prompts.buckets.map((bucket, index) => ({
        label: BUCKET_LABEL[bucket.label] ?? bucket.label,
        value: bucket.count,
        display: `${num.format(bucket.count)} 条`,
        tone: index === 0 ? 'warn' : undefined,
      }))} />
      <details className="coach-fold"><summary><Icon name="chev" />口径说明</summary><div className="coach-fold-body"><p>按有效字符计（中文 1 字按 2 计）。过短指少于 30 个有效字符。</p><p>约束指「只改…」「不要…」「必须…」；结构指分点、标题或「目标 / 验收」这类标签；路径指点名文件或目录。共 {num.format(prompts.multiTurnSessions)} 个 3 轮以上的对话。</p><p>提问占 {pct(curiosity.inquiryShare)}。先弄清方案和风险再动手，返工更少。</p></div></details>
    </section>

    <section className="coach-sec">
      <SectionHead title="三个比率" aside="占全部提示" />
      <div className="coach-rings">
        <Ring label="约束" value={prompts.constraintRate * 100} />
        <Ring label="结构" value={prompts.structuredFirstRate * 100} low={prompts.structuredFirstRate < 0.2} />
        <Ring label="路径" value={prompts.fileRefRate * 100} />
      </div>
    </section>

    <section className="coach-sec">
      <SectionHead title="意图" aside={TIER[curiosity.tier] ?? curiosity.tier} />
      <StackBar
        label={`提问 ${curiosity.inquiry} 条，执行 ${curiosity.execution} 条，其他 ${curiosity.other} 条`}
        segments={[
          { label: `提问 ${num.format(curiosity.inquiry)}`, value: curiosity.inquiry, tone: 's2' },
          { label: `执行 ${num.format(curiosity.execution)}`, value: curiosity.execution, tone: 's1' },
          { label: `其他 ${num.format(curiosity.other)}`, value: curiosity.other, tone: 's3' },
        ]}
      />
    </section>

    <details className="coach-fold">
      <summary><Icon name="chev" />详情 · 改写示例</summary>
      <div className="coach-fold-body">
        <p>中位 {num.format(prompts.medianChars)} 字，平均 {num.format(prompts.averageChars)} 字；每个对话平均 {prompts.perSession.toFixed(1)} 轮。</p>
        {example && <div className="coach-example"><span>规则示范</span><pre>{example}</pre></div>}
      </div>
    </details>
  </div>
}

/* ================= 上下文与成本 ================= */

export function ContextTab({ data }: TabProps) {
  const usage = data.usage
  const input = tokenParts(usage.inputTokens)
  const output = tokenParts(usage.outputTokens)
  const cacheRate = Math.max(0, Math.min(1, usage.cacheRate))
  const missTokens = Math.max(0, usage.inputTokens - usage.cacheReadTokens)
  const failPercent = pct(usage.toolErrorRate)
  return <div className="coach-pad">
    <section className="coach-sec">
      <div className="coach-stats coach-stats--four coach-stats--big">
        <Stat label="输入 token" value={input.value} unit={input.unit} tone="key" />
        <Stat label="输出 token" value={output.value} unit={output.unit} hint={`其中推理 ${tokenParts(usage.reasoningTokens).value}${tokenParts(usage.reasoningTokens).unit ?? ''}`} />
        <Stat label="缓存命中" value={Math.round(cacheRate * 100)} unit="%" hint={`读取 ${tokenParts(usage.cacheReadTokens).value}${tokenParts(usage.cacheReadTokens).unit ?? ''}`} />
        <Stat label="单轮中位耗时" value={duration(usage.medianTurnMs)} hint={`首字中位 ${duration(usage.medianFirstTokenMs)}`} />
      </div>
      <div className="coach-counts">
        <span className="coach-cnt"><Icon name="compress" /><b className="num">{num.format(usage.compactions)}</b><span className="k">压缩</span></span>
        <span className="coach-cnt"><Icon name="cut" /><b className="num">{num.format(usage.contextExceeded)}</b><span className="k">截断</span></span>
        <span className="coach-cnt"><Icon name="pause" /><b className="num">{num.format(usage.cancelledTurns)}</b><span className="k">中断</span></span>
        <span className="coach-cnt"><Icon name="alert" /><b className="num">{num.format(usage.toolErrors)}</b><span className="k">失败</span></span>
      </div>
    </section>

    <section className="coach-sec">
      <SectionHead title="输入 token 去向" aside="命中按缓存价计费" />
      {usage.inputTokens > 0
        ? <>
          <StackBar
            label={`命中缓存 ${pct(cacheRate)}，未命中 ${pct(1 - cacheRate)}`}
            segments={[
              { label: `命中 ${pct(cacheRate)}`, value: Math.max(cacheRate, 0.0001), tone: 's1' },
              { label: `未命中 ${pct(1 - cacheRate)}`, value: Math.max(1 - cacheRate, 0.0001), tone: 's3' },
            ]}
          />
          <div className="coach-legend">
            <span><i className="is-blue" />命中缓存 <b className="num">{tokenParts(usage.cacheReadTokens).value}{tokenParts(usage.cacheReadTokens).unit}</b></span>
            <span><i className="is-soft" />未命中 <b className="num">{tokenParts(missTokens).value}{tokenParts(missTokens).unit}</b></span>
            <span><i className="is-mid" />写入 <b className="num">{tokenParts(usage.cacheWriteTokens).value}{tokenParts(usage.cacheWriteTokens).unit}</b></span>
          </div>
        </>
        : <p className="coach-muted">这个范围没有 token 记录。</p>}
    </section>

    <div className="coach-two">
      <section className="coach-sec">
        <SectionHead title="模型" aside="回复" />
        {usage.models.length === 0
          ? <p className="coach-muted">没有回复记录。</p>
          : <HBars items={usage.models.map((model, index) => ({
            label: model.name,
            value: model.replies,
            display: `${num.format(model.replies)} 次`,
            tone: index === 0 ? undefined : 'soft',
          }))} />}
      </section>
      <section className="coach-sec">
        <SectionHead title="工具失败" aside={<><b className="num">{num.format(usage.toolErrors)}</b> 次 · <b className="num">{failPercent}</b></>} />
        {usage.errorTools.length === 0
          ? <p className="coach-muted">没有工具失败记录。</p>
          : <HBars
            items={usage.errorTools.map((tool) => ({ label: tool.name, value: tool.count, display: `${num.format(tool.count)} 次`, tone: 'warn' }))}
            max={Math.max(1, usage.toolErrors)}
          />}
      </section>
    </div>

    <details className="coach-fold">
      <summary><Icon name="chev" />详情 · 费用与异常</summary>
      <div className="coach-fold-body">
        <p>费用：ZCode 记录 {usage.cost > 0 ? `$${usage.cost.toFixed(2)}` : '暂不可用'}；部分服务不上报金额，这里不自行换算。</p>
        <p>输出 token 中含推理 <b className="num">{num.format(usage.reasoningTokens)}</b>，首字中位 {duration(usage.medianFirstTokenMs)}。</p>
        <p>共 {num.format(usage.replies)} 次模型回复，{num.format(usage.failedReplies)} 次失败回复；工具调用 {num.format(usage.toolCalls)} 次。</p>
        <p>压缩后早期约束可能被淡化；长任务中途先让 AI 总结再继续。</p>
      </div>
    </details>
  </div>
}

/* ================= 节奏 ================= */

export function RhythmTab({ data }: TabProps) {
  const rhythm = data.rhythm
  const hours = Array.from({ length: 24 }, (_, index) => rhythm.hours[index] ?? 0)
  const weekdays = Array.from({ length: 7 }, (_, index) => rhythm.weekdays[index] ?? 0)
  const peak = Math.max(...hours)
  const peakHour = hours.indexOf(peak)
  const flow = rhythm.flowAverage == null ? null : Math.round(rhythm.flowAverage)
  return <div className="coach-pad">
    <section className="coach-sec">
      <SectionHead title="24 小时" aside={<>峰值 <b className="num">{peakHour}</b> 时 · 深色为 <span className="num">22–6</span> 时</>} />
      <HourChart hours={hours} />
    </section>

    <div className="coach-two">
      <section className="coach-sec">
        <SectionHead title="星期" aside={<><b className="num">{num.format(data.sessions)}</b> 次</>} />
        <WeekChart weekdays={weekdays} />
      </section>
      <section className="coach-sec">
        <SectionHead title="时段占比" />
        <div className="coach-rings coach-rings--duo">
          <Ring label="深夜" value={rhythm.lateNightShare * 100} />
          <Ring label="周末" value={rhythm.weekendShare * 100} />
        </div>
      </section>
    </div>

    <div className="coach-two coach-second-screen">
      <section className="coach-sec">
        <SectionHead title="心流" aside="越少打断" />
        <div className="coach-flow">
          <span className="v num">{flow ?? '—'}</span>
          <span className="of num">/100</span>
          <Meter value={flow ?? 0} max={100} label={flow == null ? '没有可用的心流数据' : `平均心流 ${flow} 分`} />
        </div>
      </section>
      <section className="coach-sec">
        <SectionHead title="对话长短" aside={<><b className="num">{num.format(data.sessions)}</b> 个</>} />
        <div className="coach-stats">
          <Stat label="超长（50 轮以上）" value={num.format(rhythm.megaSessions)} unit="个" />
          <Stat label="只有 1 轮" value={num.format(rhythm.abandonedSessions)} unit="个" />
        </div>
      </section>
    </div>

    <details className="coach-fold">
      <summary><Icon name="chev" />详情 · 活跃与连续使用</summary>
      <div className="coach-fold-body">
        <p>活跃 <b className="num">{num.format(rhythm.activeDays)}</b> 天 · 估算工作 <b className="num">{rhythm.workHours.toFixed(1)}</b> 小时 · 连续使用 <b className="num">{num.format(rhythm.streak)}</b> 天。</p>
        {rhythm.streak >= 14 && <p className="coach-warn">已连续使用 {num.format(rhythm.streak)} 天，注意休息。</p>}
        <p>深夜为 22 点到次日 5 点；心流只统计 3 轮以上的对话。</p>
      </div>
    </details>
  </div>
}

/* ================= 产出 ================= */

export function OutputTab({ data }: TabProps) {
  const output = data.output
  const max = Math.max(1, output.added, output.removed)
  const languageTotal = output.languages.reduce((sum, language) => sum + language.count, 0)
  const other = Math.max(0, output.added - languageTotal)
  const languages: HBarItem[] = output.languages.map((language) => ({ label: `.${language.name}`, value: language.count, display: `${num.format(language.count)} 行` }))
  if (other > 0) languages.push({ label: '其他', value: other, display: `${num.format(other)} 行`, tone: 'soft' })
  return <div className="coach-pad">
    <section className="coach-sec">
      <SectionHead title="删与增" aside={<>净增 <b className="num">{output.net >= 0 ? '+' : '−'}{num.format(Math.abs(output.net))}</b> 行 · <b className="num">{num.format(output.files)}</b> 个文件</>} />
      <div className="coach-diverge" role="img" aria-label={`删除 ${output.removed} 行，新增 ${output.added} 行`}>
        <div className="l"><i style={{ width: `${output.removed / max * 100}%` }} /></div>
        <div className="r"><i style={{ width: `${output.added / max * 100}%` }} /></div>
      </div>
      <div className="coach-diverge-k">
        <span>删除 <b className="num">−{num.format(output.removed)}</b></span>
        <span>新增 <b className="num">+{num.format(output.added)}</b></span>
      </div>
    </section>

    <section className="coach-sec">
      <SectionHead title="语言占比" aside="新增行数" />
      {output.languages.length === 0
        ? <p className="coach-muted">没有 AI 写入文件的记录。</p>
        : <HBars items={languages} />}
    </section>

    <details className="coach-fold">
      <summary><Icon name="chev" />详情 · 编辑与写入</summary>
      <div className="coach-fold-body">
        <p>编辑 {num.format(output.edits)} 次，整文件写入 {num.format(output.writes)} 次。Markdown 占 AI 写入的 {pct(output.markdownShare)}。</p>
        <p>行数按 AI 编辑工具的新旧文本估算：编辑按替换前后的行数，整文件写入按全部行数。不含 AI 通过命令行生成的文件。</p>
      </div>
    </details>
  </div>
}

/* ================= 技能发现 ================= */

export function SkillsTab({ data, days, project, aiReady, onSaveTemplate, onConfigure }: TabProps) {
  const ai = useAi()
  const [saved, setSaved] = useState<Set<string>>(new Set())
  if (data.clusters.length === 0) return <div className="coach-pad">
    <EmptyState kind="skills" title="还没有可以固定的做法" description="没有发现重复出现 3 次以上的同类提示。" />
  </div>
  const saveCluster = (id: string, title: string, body: string) => {
    void onSaveTemplate({ title, body, tags: ['重复提示'], source: '技能发现' }).then(() => setSaved((current) => new Set(current).add(id)))
  }
  return <div className="coach-pad">
    <section className="coach-sec">
      <SectionHead title="可以固定下来的做法" aside="同一类提示出现 3 次以上">
        <button type="button" className="coach-btn" disabled={!aiReady} title={aiReady ? undefined : '先在模型设置里配置模型'} onClick={() => { void ai.start({ kind: 'skills', days, project }) }}>
          <Icon name="layers" />让 AI 整理成模板
        </button>
      </SectionHead>
      <div className="coach-skills">
        {data.clusters.map((cluster) => <details className="coach-skill" key={cluster.id}>
          <summary>
            <span className="coach-skill-times num">{num.format(cluster.count)}<small>次</small></span>
            <span>
              <span className="coach-skill-name">{cluster.excerpt}</span>
              <span className="coach-skill-tag">{num.format(cluster.sessions)} 个对话 · 约省 {num.format(cluster.savedMinutes)} 分钟</span>
            </span>
            <Icon name="chev" />
          </summary>
          <div className="coach-skill-body">
            <p>{cluster.excerpt}</p>
            <div className="coach-actions">
              <button type="button" className="coach-btn" disabled={saved.has(cluster.id)} onClick={() => saveCluster(cluster.id, cluster.excerpt.slice(0, 24), cluster.excerpt)}>
                {saved.has(cluster.id) ? '已存入模板库' : '存为模板'}
              </button>
            </div>
          </div>
        </details>)}
      </div>
      <AiStatus ai={ai} idle={!aiReady ? <AiOfflineHint onConfigure={onConfigure} /> : undefined}>{(result) => {
        const items = list(result.data.items).map(obj).filter((item) => item.worth === true)
        if (!items.length) return <p className="coach-state" role="status">模型认为这些提示暂时不值得做成模板。</p>
        return <div className="coach-result">
          <div className="rh"><Icon name="spark" />AI 建议的模板</div>
          {items.map((item, index) => {
            const key = `ai-${str(item.id)}-${index}`
            return <div className="coach-ai-template" key={key}>
              <h3>{str(item.title)}</h3>
              <pre>{str(item.template)}</pre>
              <p className="coach-muted">{str(item.reason)}</p>
              <button type="button" className="coach-btn" disabled={saved.has(key)} onClick={() => {
                void onSaveTemplate({ title: str(item.title) || '未命名模板', body: str(item.template), tags: list(item.tags).map(str).filter(Boolean), source: '技能发现 · AI' })
                  .then(() => setSaved((current) => new Set(current).add(key)))
              }}>{saved.has(key) ? '已存入模板库' : '存入模板库'}</button>
            </div>
          })}
        </div>
      }}</AiStatus>
    </section>
    <PreviewDialog ai={ai} />
  </div>
}

/* ================= 学习 ================= */

interface QuizRecord { at: number; correct: number; total: number; difficulty: string }
const QUIZ_KEY = 'coach.quiz.history'
const readHistory = (): QuizRecord[] => {
  try { return (JSON.parse(localStorage.getItem(QUIZ_KEY) ?? '[]') as QuizRecord[]).slice(0, 20) } catch { return [] }
}

export function LearnTab({ data, days, project, aiReady, onConfigure }: TabProps) {
  const ai = useAi()
  const [difficulty, setDifficulty] = useState<'easy' | 'medium' | 'hard'>('medium')
  const [answers, setAnswers] = useState<Record<number, number>>({})
  const [history, setHistory] = useState<QuizRecord[]>(readHistory)
  const [recorded, setRecorded] = useState(false)
  const questions = ai.flow.stage === 'done' ? list(ai.flow.result.data.questions).map(obj) : []
  const finished = questions.length > 0 && questions.every((_, index) => answers[index] !== undefined)
  const weak = weakest(data.groups)
  const focus = bySeverity(data.findings.filter((finding) => finding.status === 'triggered' && (!weak || finding.group === weak.id)))[0]
    ?? bySeverity(data.findings.filter((finding) => finding.status === 'triggered'))[0]
  useEffect(() => {
    if (!finished || recorded) return
    const correct = questions.filter((question, index) => Number(question.answer) === answers[index]).length
    const next = [{ at: Date.now(), correct, total: questions.length, difficulty }, ...history].slice(0, 20)
    try { localStorage.setItem(QUIZ_KEY, JSON.stringify(next)) } catch { /* history is optional */ }
    setHistory(next)
    setRecorded(true)
  }, [finished, recorded, questions, answers, history, difficulty])
  const begin = () => { setAnswers({}); setRecorded(false); void ai.start({ kind: 'quiz', days, project, difficulty }) }
  return <div className="coach-pad">
    <section className="coach-sec">
      <SectionHead title="今天练一个" aside={weak ? `针对 ${weak.name}` : '暂无可评估分组'} />
      {focus
        ? <div className="coach-lesson">
          <div>
            <div className="lh">本期触发</div>
            <strong>{focus.title}</strong>
            <p className="coach-muted">{focus.metric}</p>
          </div>
          <div>
            <div className="lh">可以这样改</div>
            <p>{focus.fix}</p>
            {focus.example && <pre className="coach-tpl-body">{focus.example}</pre>}
          </div>
        </div>
        : <p className="coach-muted">这个范围没有触发问题，换一个时段看看。</p>}
    </section>

    <section className="coach-sec">
      <SectionHead title="练习题" aside="模型按触发的问题出 3 道单选题">
        <div className="coach-seg coach-seg--light" role="group" aria-label="难度">
          {(['easy', 'medium', 'hard'] as const).map((level) => <button key={level} type="button" aria-pressed={difficulty === level} onClick={() => setDifficulty(level)}>
            {level === 'easy' ? '入门' : level === 'medium' ? '中等' : '进阶'}
          </button>)}
        </div>
        <button type="button" className="coach-btn coach-btn--solid" disabled={!aiReady} title={aiReady ? undefined : '先在模型设置里配置模型'} onClick={begin}>出题</button>
      </SectionHead>
      <AiStatus ai={ai} idle={!aiReady
        ? <AiOfflineHint onConfigure={onConfigure} />
        : <p className="coach-muted">选好难度后点「出题」，模型会结合本期的触发项出题。</p>}>
        {() => {
          if (!questions.length) return <p className="coach-state" role="status">模型没有返回题目，请重试。</p>
          return <ol className="coach-quiz">
            {questions.map((question, index) => {
              const answer = Number(question.answer)
              const picked = answers[index]
              return <li key={index}>
                <p>{str(question.question)}</p>
                <div role="radiogroup" aria-label={`第 ${index + 1} 题`}>
                  {list(question.choices).map((choice, choiceIndex) => <button
                    key={choiceIndex}
                    type="button"
                    role="radio"
                    aria-checked={picked === choiceIndex}
                    disabled={picked !== undefined}
                    className={picked === undefined ? '' : choiceIndex === answer ? 'is-right' : picked === choiceIndex ? 'is-wrong' : ''}
                    onClick={() => setAnswers((current) => ({ ...current, [index]: choiceIndex }))}
                  ><span className="k">{String.fromCharCode(65 + choiceIndex)}</span><span>{str(choice)}</span></button>)}
                </div>
                {picked !== undefined && <p className="coach-qfb"><b>{picked === answer ? '答对了。' : `正确答案是 ${String.fromCharCode(65 + answer)}。`}</b>{str(question.explanation)}</p>}
              </li>
            })}
          </ol>
        }}
      </AiStatus>
    </section>

    {history.length > 0 && <section className="coach-sec">
      <SectionHead title="最近成绩" />
      <div className="coach-history">
        {history.slice(0, 8).map((record) => <div className="coach-history-row" key={record.at}>
          <span>{dateTime.format(record.at)}</span>
          <Meter value={record.correct} max={record.total} label={`${record.correct}/${record.total}`} />
          <span className="num">{record.correct}/{record.total}</span>
        </div>)}
      </div>
    </section>}
    <PreviewDialog ai={ai} />
  </div>
}

/* ================= 模板库 ================= */

export function TemplatesTab({ aiReady }: { aiReady: boolean }) {
  const [items, setItems] = useState<Template[]>([])
  const [query, setQuery] = useState('')
  const [editing, setEditing] = useState<TemplateInput | null>(null)
  const [message, setMessage] = useState<string>()
  const [importing, setImporting] = useState(false)
  const [importText, setImportText] = useState('')
  const [loaded, setLoaded] = useState(false)
  const ai = useAi()
  const load = () => coachApi.templates().then(setItems).catch(() => setMessage('模板库读取失败。')).finally(() => setLoaded(true))
  useEffect(() => { void load() }, [])
  const filtered = useMemo(() => {
    const keyword = query.trim().toLowerCase()
    return keyword ? items.filter((template) => [template.title, template.body, ...template.tags].some((value) => value.toLowerCase().includes(keyword))) : items
  }, [items, query])
  const save = async () => {
    if (!editing) return
    try {
      await coachApi.saveTemplate(editing)
      setEditing(null)
      setMessage('已保存。')
      await load()
    } catch { setMessage('保存失败：标题和正文都不能为空。') }
  }
  const copy = async (template: Template) => {
    try {
      await navigator.clipboard.writeText(template.body)
      void coachApi.useTemplate(template.id).then(load).catch(() => {})
      setMessage(`已复制「${template.title}」。`)
    } catch { setMessage('复制失败，请手动选中正文复制。') }
  }
  const exportAll = async () => {
    try {
      await navigator.clipboard.writeText(await coachApi.exportTemplates())
      setMessage(`已把 ${items.length} 个模板以 Markdown 复制到剪贴板。`)
    } catch { setMessage('导出失败。') }
  }
  const importAll = async () => {
    try {
      const count = await coachApi.importTemplates(importText)
      setImporting(false)
      setImportText('')
      setMessage(`导入了 ${count} 个模板。`)
      await load()
    } catch { setMessage('导入失败，检查 Markdown 格式。') }
  }
  return <div className="coach-pad">
    <section className="coach-sec">
      <SectionHead title="开场模板" aside="点开可改再复制">
        <button type="button" className="coach-btn" onClick={() => setEditing({ title: '', body: '', tags: [], source: '手动' })}>新建</button>
        <button type="button" className="coach-btn" onClick={() => setImporting((value) => !value)}>导入</button>
        <button type="button" className="coach-btn" disabled={!items.length} onClick={() => { void exportAll() }}>导出</button>
      </SectionHead>
      {message && <p className="coach-muted" role="status">{message}</p>}
      {importing && <div className="coach-editor">
        <label>粘贴 Markdown（每个模板以「## 标题」开头，正文放在代码块里）<textarea rows={6} value={importText} onChange={(event) => setImportText(event.target.value)} /></label>
        <div className="coach-actions">
          <button type="button" className="coach-btn" onClick={() => setImporting(false)}>取消</button>
          <button type="button" className="coach-btn coach-btn--solid" disabled={!importText.trim()} onClick={() => { void importAll() }}>导入</button>
        </div>
      </div>}
      {editing && <div className="coach-editor">
        <label>标题<input value={editing.title} maxLength={80} onChange={(event) => setEditing({ ...editing, title: event.target.value })} /></label>
        <label>正文<textarea rows={8} value={editing.body} onChange={(event) => setEditing({ ...editing, body: event.target.value })} /></label>
        <label>标签（用逗号分隔）<input value={editing.tags.join('，')} onChange={(event) => setEditing({ ...editing, tags: event.target.value.split(/[,，、]/).map((tag) => tag.trim()).filter(Boolean) })} /></label>
        <div className="coach-actions">
          <button type="button" className="coach-btn" disabled={!aiReady || !editing.body.trim()} title={aiReady ? '让 AI 补全目标、约束和验收' : '先在模型设置里配置模型'}
            onClick={() => { void ai.start({ kind: 'rewrite', text: editing.body }) }}>AI 优化</button>
          <button type="button" className="coach-btn" onClick={() => setEditing(null)}>取消</button>
          <button type="button" className="coach-btn coach-btn--solid" onClick={() => { void save() }}>保存</button>
        </div>
        <AiStatus ai={ai}>{(result) => <div className="coach-result">
          <div className="rh"><Icon name="spark" />AI 优化</div>
          <pre>{str(result.data.rewrite)}</pre>
          {list(result.data.changes).length > 0 && <ul>{list(result.data.changes).map((change, index) => <li key={index}>{str(change)}</li>)}</ul>}
          {list(result.data.questions).length > 0 && <p className="coach-muted">还需要补充：{list(result.data.questions).map(str).join('；')}</p>}
          <button type="button" className="coach-btn" onClick={() => { setEditing({ ...editing, body: str(result.data.rewrite) }); ai.cancel() }}>用这个版本</button>
        </div>}</AiStatus>
      </div>}
      {items.length > 0 && <input className="coach-search" type="search" placeholder="搜索标题、正文或标签" value={query} onChange={(event) => setQuery(event.target.value)} aria-label="搜索模板" />}
      {loaded && items.length === 0
        ? <EmptyState kind="template" title="模板库还是空的" description="还没有模板。从「下一步要改」或「技能发现」存一个开场模板，以后直接改一改就能用。" />
        : filtered.length === 0
          ? <p className="coach-muted">没有匹配的模板。</p>
          : <div className="coach-tpls">
            {filtered.map((template) => <details className="coach-tpl" key={template.id}>
              <summary>
                <h3 className="coach-tpl-name">{template.title}</h3>
                <span className="coach-tpl-sub">{template.source} · 用过 {template.uses} 次</span>
                <Icon name="chev" />
              </summary>
              <div className="coach-tpl-wrap">
                <pre className="coach-tpl-body">{template.body}</pre>
                {template.tags.length > 0 && <p className="coach-tags">{template.tags.map((tag) => <span key={tag}>{tag}</span>)}</p>}
                <div className="coach-actions">
                  <button type="button" className="coach-btn" onClick={() => { void copy(template) }}><Icon name="copy" />复制</button>
                  <button type="button" className="coach-btn" onClick={() => setEditing({ id: template.id, title: template.title, body: template.body, tags: template.tags, source: template.source })}>编辑</button>
                  <button type="button" className="coach-btn" onClick={() => { if (window.confirm(`删除模板「${template.title}」？`)) void coachApi.deleteTemplate(template.id).then(load) }}>删除</button>
                </div>
              </div>
            </details>)}
          </div>}
    </section>
    <PreviewDialog ai={ai} />
  </div>
}

/* ================= 本对话 ================= */

const HIGH_FLAGS = new Set(['unstructured-start', 'frustration', 'tone', 'overflow', 'long-loop'])
const MID_FLAGS = new Set(['short', 'no-constraint', 'cancelled', 'speed-accept', 'high-effort', 'verbose-output', 'late'])

const flagTone = (code: string) => HIGH_FLAGS.has(code) ? 'high' : MID_FLAGS.has(code) ? 'mid' : 'ok'

export function ConversationReview({ data, days, project, aiReady, onSaveTemplate, onConfigure, conversation, projectName, updatedAt }: TabProps & {
  conversation: string
  projectName?: string
  updatedAt?: number
}) {
  const ai = useAi()
  const [saved, setSaved] = useState(false)
  const turns = data.turns
  const flagged = turns.filter((turn) => turn.flags.length > 0).length
  const firstChars = turns[0]?.chars ?? 0
  const toolTotal = turns.reduce((sum, turn) => sum + turn.tools, 0)
  return <div className="coach-pad">
    <div className="coach-conv-head">
      <p className="coach-conv-sub">
        {projectName ? `「${projectName}」 · ` : ''}{updatedAt ? `最近活动 ${dateTime.format(updatedAt)} · ` : ''}只读分析本机记录
      </p>
      <div className="coach-conv-facts">
        <span className="key"><b className="num">{num.format(turns.length)}</b> 轮</span>
        <span><b className="num">{num.format(flagged)}</b> 轮有标记</span>
        <span><b className="num">{num.format(firstChars)}</b> 字 · 首条</span>
        <span><b className="num">{num.format(toolTotal)}</b> 次工具</span>
      </div>
    </div>

    <section className="coach-sec">
      <SectionHead title="逐轮诊断" aside={turns.length ? `${flagged} 轮有标记` : undefined}>
        <button type="button" className="coach-btn" disabled={!aiReady || !turns.length} title={aiReady ? undefined : '先在模型设置里配置模型'}
          onClick={() => { setSaved(false); void ai.start({ kind: 'review', days, project: project ?? '', conversation }) }}>
          <Icon name="spark" />AI 点评
        </button>
      </SectionHead>
      {!aiReady && <AiOfflineHint onConfigure={onConfigure} />}
      <AiStatus ai={ai}>{(result) => <ReviewResult result={result} onSaveTemplate={onSaveTemplate} saved={saved} onSaved={() => setSaved(true)} />}</AiStatus>
      {turns.length === 0
        ? <p className="coach-state" role="status">这条对话没有可分析的提示。</p>
        : <div className="coach-turns">
          {turns.map((turn) => <details className="coach-turn-d" key={turn.index}>
            <summary>
              <span className="no num">{String(turn.index).padStart(2, '0')}</span>
              <span className="t" title={turn.excerpt}>{turn.excerpt}</span>
              <span className="time">{clock.format(turn.at)}</span>
              <span className="tdots" role="img" aria-label={turn.flags.length ? turn.flags.map((flag) => `${flag.label}：${flag.tip}`).join('；') : '这一轮没有标记'}>
                {turn.flags.length
                  ? turn.flags.map((flag) => <i key={flag.code} className={flagTone(flag.code)} title={flag.label} />)
                  : <i className="ok" title="无标记" />}
              </span>
              <Icon name="chev" />
            </summary>
            <div className="coach-turn-body">
              <div className="user">“{turn.excerpt}”<span className="len num">{num.format(turn.chars)} 字</span></div>
              <div className="coach-turn-facts">
                <span>工具 {num.format(turn.tools)} 次</span>
                <span>写入 {num.format(turn.lines)} 行</span>
                <span>输出 {num.format(turn.outputTokens)} token</span>
                <span>耗时 {duration(turn.elapsedMs)}</span>
              </div>
              {turn.flags.map((flag) => <div className="find" key={flag.code}>
                <span className={`coach-chip coach-chip--${flagTone(flag.code)}`}>{flag.label}</span>
                <span>{flag.tip}</span>
              </div>)}
            </div>
          </details>)}
        </div>}
    </section>
    <PreviewDialog ai={ai} />
  </div>
}

function ReviewResult({ result, onSaveTemplate, saved, onSaved }: {
  result: { data: Record<string, unknown> }
  onSaveTemplate: (input: TemplateInput) => Promise<void>
  saved: boolean
  onSaved: () => void
}) {
  const data = result.data
  const rewrite = obj(data.rewrite)
  return <div className="coach-result">
    <div className="rh"><Icon name="spark" />AI 点评</div>
    <p><strong>{str(data.summary)}</strong>{typeof data.score === 'number' && <span className="coach-muted"> · {data.score} 分</span>}</p>
    {list(data.issues).length > 0 && <ol className="coach-issues-list">
      {list(data.issues).map(obj).map((issue, index) => <li key={index}>
        <strong>第 {String(issue.turn ?? '?')} 轮：{str(issue.problem)}</strong>
        {str(issue.impact) && <p>影响：{str(issue.impact)}</p>}
        {str(issue.advice) && <p>下次：{str(issue.advice)}</p>}
      </li>)}
    </ol>}
    {list(data.strengths).length > 0 && <p className="coach-muted">做得好：{list(data.strengths).map(str).join('；')}</p>}
    {str(rewrite.text) && <div className="coach-rewrite">
      <h3>{str(rewrite.title) || '改写示范'}</h3>
      <pre>{str(rewrite.text)}</pre>
      <button type="button" className="coach-btn" disabled={saved} onClick={() => {
        void onSaveTemplate({ title: str(rewrite.title) || '改写示范', body: str(rewrite.text), tags: ['AI 点评'], source: 'AI 点评' }).then(onSaved)
      }}>{saved ? '已存入模板库' : '存入模板库'}</button>
    </div>}
  </div>
}
