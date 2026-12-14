export type CoachDays = 7 | 30

export interface CoachConversation {
  id: string
  title: string
  createdAt: number
  updatedAt: number
}

export interface CoachSnapshot {
  days: CoachDays
  project: string | null
  conversation: string | null
  daily: { date: string; sessions: number }[]
  activeDays: number
  totalSessions: number
  projects: { id: string; name: string; sessionCount: number }[]
  conversations: CoachConversation[]
  tools: { name: string; count: number }[]
  totalToolCalls: number
}

export interface NamedCount { name: string; count: number }

export interface Evidence {
  conversation: string
  project: string
  title: string
  at: number
  excerpt: string
}

export type FindingStatus = 'triggered' | 'passed' | 'insufficient'
export type Severity = 'high' | 'medium' | 'low' | 'none'
export type RuleGroup = 'task' | 'verify' | 'rules' | 'session'
/** Where a rule's threshold came from. See docs/scoring-standard.md section 3. */
export type ThresholdSource = 'official_partial' | 'upstream_default' | 'upstream_changed' | 'plugin_own' | 'uncalibrated'

export interface Finding {
  id: string
  group: RuleGroup
  title: string
  status: FindingStatus
  severity: Severity
  metric: string
  threshold: string
  source: ThresholdSource
  fix: string
  example: string | null
  evidence: Evidence[]
}

export interface TurnView {
  index: number
  at: number
  excerpt: string
  chars: number
  tools: number
  lines: number
  outputTokens: number
  elapsedMs: number | null
  flags: { code: string; label: string; tip: string }[]
}

export interface CoachInsights {
  /** 1 = five groups, penalties 25/12/5; 2 = four groups, 12/7/3. Scores across versions are not comparable. */
  schemaVersion: number
  days: CoachDays
  project: string | null
  conversation: string | null
  sessions: number
  prompts: {
    count: number
    averageChars: number
    medianChars: number
    buckets: { label: string; count: number }[]
    shortRate: number
    constraintRate: number
    structuredFirstRate: number
    multiTurnSessions: number
    fileRefRate: number
    perSession: number
    curiosity: { inquiry: number; execution: number; other: number; inquiryShare: number; tier: string }
  }
  usage: {
    replies: number
    inputTokens: number
    outputTokens: number
    reasoningTokens: number
    cacheReadTokens: number
    cacheWriteTokens: number
    cost: number
    cacheRate: number
    models: { name: string; replies: number; tokens: number; cost: number }[]
    compactions: number
    contextExceeded: number
    toolCalls: number
    toolErrors: number
    toolErrorRate: number
    errorTools: NamedCount[]
    cancelledTurns: number
    failedReplies: number
    medianFirstTokenMs: number | null
    medianTurnMs: number | null
  }
  rhythm: {
    hours: number[]
    weekdays: number[]
    activeDays: number
    workHours: number
    streak: number
    lateNightShare: number
    weekendShare: number
    flowAverage: number | null
    flows: { conversation: string; project: string; title: string; score: number; label: string; prompts: number }[]
    megaSessions: number
    abandonedSessions: number
  }
  output: {
    added: number
    removed: number
    net: number
    files: number
    edits: number
    writes: number
    languages: NamedCount[]
    markdownShare: number
  }
  clusters: { id: string; count: number; sessions: number; excerpt: string; savedMinutes: number }[]
  findings: Finding[]
  groups: { id: RuleGroup; name: string; score: number; triggered: number; evaluated: number }[]
  turns: TurnView[]
  /** Real turns the learn tab builds questions from, most instructive first. */
  scenarios: Scenario[]
}

/** A real turn the learn tab can pose a question around. All text is masked. */
export interface Scenario {
  prompt: string
  /** Tail of the assistant's last reply before the prompt: where the work stood. */
  reply: string | null
  /** The previous prompt in the same conversation, if any. */
  before: string | null
  /** What the record shows happened next: tools, lines, time. */
  outcome: string
  /** Rule ids this turn illustrates, all triggered in this period. */
  tags: string[]
  /** 1-based position in its conversation. */
  turn: number
  /** Workspace name, never the internal id. */
  project: string
}

export interface ModelSettings {
  endpoint: string
  model: string
  temperature: number
  timeoutSecs: number
  useSystemProxy: boolean
  previewBeforeSend: boolean
  hasKey: boolean
  configured: boolean
  endpointHost: string
}

export interface ModelSettingsInput {
  endpoint: string
  model: string
  temperature: number
  timeoutSecs: number
  useSystemProxy: boolean
  previewBeforeSend: boolean
  apiKey?: string
  clearKey?: boolean
}

export interface ConnectionReport { latencyMs: number; reply: string; model: string }

export type QuizMode = 'choice' | 'blank' | 'mixed'
export type QuizCount = 3 | 5 | 10

export type AiTask =
  | { kind: 'review'; days: CoachDays; project: string; conversation: string }
  | { kind: 'explain'; days: CoachDays; project: string | null; conversation: string | null; rule: string }
  | { kind: 'skills'; days: CoachDays; project: string | null }
  | { kind: 'quiz'; days: CoachDays; project: string | null; difficulty: 'easy' | 'medium' | 'hard'; mode: QuizMode; count: QuizCount }
  | { kind: 'grade'; questions: { scene: string; ask: string; answer: string }[] }
  | { kind: 'rewrite'; text: string; goal?: string }

export interface PreviewSection { id: string; label: string; text: string; removable: boolean }

export interface Preview {
  id: string
  host: string
  model: string
  sections: PreviewSection[]
  chars: number
  needsConfirm: boolean
}

export interface AiResult { kind: AiTask['kind']; data: Record<string, unknown> }

export interface Template {
  id: string
  title: string
  body: string
  tags: string[]
  source: string
  createdAt: number
  updatedAt: number
  uses: number
}

export interface TemplateInput { id?: string; title: string; body: string; tags: string[]; source: string }
