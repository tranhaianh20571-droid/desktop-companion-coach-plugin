// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { coachApi, getCoachSnapshot, modelApi } from '@/shell/ipc'
import { CoachView } from './CoachView'
import { VISIBILITY_KEY, loadHiddenEntries } from './hiddenEntries'
import type { CoachInsights, CoachSnapshot, Finding } from './types'

vi.mock('@/shell/ipc', () => ({
  getCoachSnapshot: vi.fn(),
  coachApi: {
    insights: vi.fn(),
    prepare: vi.fn(),
    send: vi.fn(),
    discard: vi.fn(async () => undefined),
    templates: vi.fn(async () => []),
    saveTemplate: vi.fn(async () => ({})),
    deleteTemplate: vi.fn(),
    useTemplate: vi.fn(),
    exportTemplates: vi.fn(),
    importTemplates: vi.fn(),
    openSettings: vi.fn(async () => undefined),
  },
  modelApi: { get: vi.fn(), save: vi.fn(), test: vi.fn() },
}))
const request = vi.mocked(getCoachSnapshot)
const insights = vi.mocked(coachApi.insights)
const sample: CoachSnapshot = {
  days: 7,
  project: null,
  conversation: null,
  conversations: [],
  daily: [{ date: '2026-11-18', sessions: 3 }],
  activeDays: 1,
  totalSessions: 3,
  projects: [{ id: 'sample', name: '示例项目', sessionCount: 3 }],
  tools: [{ name: 'Read', count: 2 }],
  totalToolCalls: 2,
}
const lazy: Finding = {
  id: 'lazy-prompting', group: 'prompt', title: '提示过短', status: 'triggered', severity: 'medium',
  metric: '短提示 6/10（60%）', threshold: '超过 30%', fix: '说清目标。', example: '把「修一下」改成…',
  evidence: [{ conversation: 'second', project: 'sample', title: '排查构建问题', at: Date.UTC(2026, 10, 18), excerpt: '修一下' }],
}
const deep: CoachInsights = {
  days: 7, project: null, conversation: null, sessions: 3,
  prompts: { count: 10, averageChars: 40, medianChars: 20, buckets: [{ label: '<30', count: 6 }], shortRate: 0.6, constraintRate: 0.1, structuredFirstRate: 0, multiTurnSessions: 1, fileRefRate: 0.2, perSession: 3.3, curiosity: { inquiry: 1, execution: 5, other: 4, inquiryShare: 0.1, tier: 'insufficient' } },
  usage: { replies: 20, inputTokens: 1000, outputTokens: 500, reasoningTokens: 0, cacheReadTokens: 800, cacheWriteTokens: 0, cost: 0, cacheRate: 0.44, models: [{ name: 'm', replies: 20, tokens: 1500, cost: 0 }], compactions: 0, contextExceeded: 0, toolCalls: 2, toolErrors: 0, toolErrorRate: 0, errorTools: [], cancelledTurns: 0, failedReplies: 0, medianFirstTokenMs: 1000, medianTurnMs: 20000 },
  rhythm: { hours: Array(24).fill(0), weekdays: Array(7).fill(0), activeDays: 1, workHours: 1, streak: 1, lateNightShare: 0, weekendShare: 0, flowAverage: null, flows: [], megaSessions: 0, abandonedSessions: 0 },
  output: { added: 10, removed: 2, net: 8, files: 1, edits: 1, writes: 0, languages: [{ name: 'ts', count: 10 }], markdownShare: 0 },
  clusters: [],
  findings: [lazy, { ...lazy, id: 'profanity', title: '提示中有粗话', status: 'passed', severity: 'none', evidence: [] }],
  groups: [
    { id: 'prompt', name: '提示词质量', score: 88, triggered: 1, evaluated: 2 },
    { id: 'hygiene', name: '会话习惯', score: 70, triggered: 0, evaluated: 2 },
    { id: 'review', name: '代码把关', score: 60, triggered: 0, evaluated: 1 },
    { id: 'tools', name: '工具与模型', score: 50, triggered: 0, evaluated: 1 },
    { id: 'context', name: '上下文管理', score: 80, triggered: 0, evaluated: 1 },
  ],
  turns: [],
}
const configured = { endpoint: 'https://x/v1', model: 'm', temperature: 0.3, timeoutSecs: 60, useSystemProxy: false, previewBeforeSend: true, hasKey: true, configured: true, endpointHost: 'x' }

beforeEach(() => {
  insights.mockResolvedValue(deep)
  vi.mocked(modelApi.get).mockResolvedValue(configured)
})
afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  vi.clearAllMocks()
  localStorage.removeItem(VISIBILITY_KEY)
  request.mockReset()
  insights.mockReset()
})

const sidebar = () => within(screen.getByRole('navigation', { name: '项目与对话' }))
const recovery = () => screen.getByRole('button', { name: /^已隐藏/ })
const hideRow = (row: HTMLElement, name: string) => {
  fireEvent.contextMenu(row)
  fireEvent.click(screen.getByRole('menuitem', { name }))
}
const second = { id: 'second', title: '排查构建问题', createdAt: Date.UTC(2026, 10, 18), updatedAt: Date.UTC(2026, 10, 18) }
const first = { ...second, id: 'first', createdAt: second.createdAt - 3600000 }
const mockSidebar = (sessions = [first, second]) => {
  request.mockImplementation(async (days, project, conversation) => ({
    ...sample, days, project, conversation,
    totalSessions: conversation ? 1 : sample.totalSessions,
    conversations: conversation ? sessions.filter((entry) => entry.id === conversation) : project ? sessions : [],
  }))
}

describe('复盘侧栏隐藏', () => {
  it('支持鼠标、键盘、窗口边缘与分别收起', async () => {
    request.mockResolvedValue(sample)
    const size = { offsetWidth: 150, offsetHeight: 44 }
    vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(size.offsetWidth)
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(size.offsetHeight)
    render(<CoachView />)
    const folder = await sidebar().findByRole('button', { name: '示例项目' })
    const all = sidebar().getByRole('button', { name: '全部会话' })
    fireEvent.contextMenu(all)
    expect(screen.queryByRole('menu')).toBeNull()
    fireEvent.contextMenu(folder, { clientX: window.innerWidth - 1, clientY: window.innerHeight - 1 })
    const menu = screen.getByRole('menu')
    expect(menu.style.left).toBe(`${window.innerWidth - size.offsetWidth - 8}px`)
    expect(menu.style.top).toBe(`${window.innerHeight - size.offsetHeight - 8}px`)
    expect(document.activeElement).toBe(menu)
    fireEvent.keyDown(menu, { key: 'ArrowDown' })
    expect(document.activeElement).toBe(screen.getByRole('menuitem'))
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
    expect(screen.queryByRole('menu')).toBeNull()
    expect(document.activeElement).toBe(folder)
    fireEvent.keyDown(folder, { key: 'F10', shiftKey: true })
    expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: '隐藏项目分组' }))
    fireEvent.pointerDown(all)
    expect(screen.queryByRole('menu')).toBeNull()
    expect(request).toHaveBeenCalledOnce()
  })

  it('逐条隐藏同名会话并在隐藏当前项时回项目，项目计数不减', async () => {
    mockSidebar()
    render(<CoachView />)
    const folder = await sidebar().findByRole('button', { name: '示例项目' })
    fireEvent.click(folder)
    const entries = await sidebar().findAllByRole('button', { name: second.title })
    fireEvent.click(entries[1])
    await waitFor(() => expect(request).toHaveBeenLastCalledWith(7, 'sample', 'second'))
    hideRow(entries[1], '隐藏会话')
    expect(await screen.findByRole('heading', { name: '示例项目', level: 1 })).toBeTruthy()
    expect(document.activeElement).toBe(folder)
    expect(sidebar().getAllByRole('button', { name: second.title })).toEqual([entries[0]])
    expect(loadHiddenEntries().map((entry) => entry.id)).toEqual(['second'])
    expect(request).toHaveBeenLastCalledWith(7, 'sample', null)
    hideRow(entries[0], '隐藏会话')
    expect(sidebar().getByText('这个项目在本时段的会话均已隐藏。')).toBeTruthy()
    expect(folder.getAttribute('aria-expanded')).toBe('true')
    expect(folder.textContent).toContain('3')
  })

  it('隐藏当前项目后回到全部，且统计和证据跳转照常', async () => {
    mockSidebar()
    render(<CoachView />)
    const folder = await sidebar().findByRole('button', { name: '示例项目' })
    fireEvent.click(folder)
    await sidebar().findAllByRole('button', { name: second.title })
    hideRow(folder, '隐藏项目分组')
    expect(screen.getByRole('heading', { name: '全部会话', level: 1 })).toBeTruthy()
    expect(sidebar().queryByRole('button', { name: '示例项目' })).toBeNull()
    expect(sidebar().queryByRole('button', { name: second.title })).toBeNull()
    expect(sidebar().getByRole('button', { name: '全部会话' }).textContent).toContain('3')
    expect(await screen.findByText('每日会话')).toBeTruthy()
    fireEvent.click(screen.getByRole('tab', { name: '习惯诊断' }))
    fireEvent.click(await screen.findByText(/详情 · 判定与证据/))
    fireEvent.click(screen.getByRole('button', { name: second.title }))
    expect(await screen.findByRole('heading', { name: second.title, level: 1 })).toBeTruthy()
    expect(insights).toHaveBeenLastCalledWith(7, 'sample', 'second')
    expect(sidebar().queryByRole('button', { name: '示例项目' })).toBeNull()
  })

  it('刷新、切换时段和重开后保留隐藏偏好，可恢复不在当前时段的项目', async () => {
    request.mockImplementation(async (days) => ({ ...sample, days, projects: days === 7 ? sample.projects : [] }))
    const view = render(<CoachView />)
    hideRow(await sidebar().findByRole('button', { name: '示例项目' }), '隐藏项目分组')
    fireEvent.click(screen.getByRole('button', { name: '刷新统计' }))
    await screen.findByText('统计已刷新。')
    expect(sidebar().queryByRole('button', { name: '示例项目' })).toBeNull()
    view.unmount()
    render(<CoachView />)
    await screen.findByText('每日会话')
    expect(sidebar().queryByRole('button', { name: '示例项目' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: '最近 30 天' }))
    await screen.findByText('每日会话')
    fireEvent.click(recovery())
    const dialog = screen.getByRole('dialog', { name: '已隐藏' })
    fireEvent.click(within(dialog).getByRole('button', { name: '恢复项目分组：示例项目' }))
    expect(within(dialog).getByText('没有隐藏的项目或会话。')).toBeTruthy()
    expect(document.activeElement).toBe(within(dialog).getByRole('button', { name: '关闭已隐藏' }))
    fireEvent(dialog, new Event('cancel', { cancelable: true }))
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(document.activeElement).toBe(recovery())
    fireEvent.click(screen.getByRole('button', { name: '最近 7 天' }))
    expect(await sidebar().findByRole('button', { name: '示例项目' })).toBeTruthy()
  })

  it('恢复分组不自动恢复此前单独隐藏的会话；写失败不更新列表', async () => {
    mockSidebar([second])
    render(<CoachView />)
    const folder = await sidebar().findByRole('button', { name: '示例项目' })
    fireEvent.click(folder)
    const row = await sidebar().findByRole('button', { name: second.title })
    const save = vi.spyOn(Storage.prototype, 'setItem')
    save.mockImplementationOnce(() => { throw new Error('quota') })
    hideRow(row, '隐藏会话')
    expect(screen.getByRole('alert').textContent).toContain('列表未更改')
    expect(sidebar().getByRole('button', { name: second.title })).toBe(row)
    hideRow(row, '隐藏会话')
    hideRow(folder, '隐藏项目分组')
    fireEvent.click(recovery())
    const dialog = within(screen.getByRole('dialog', { name: '已隐藏' }))
    const restoreProject = dialog.getByRole('button', { name: '恢复项目分组：示例项目' })
    save.mockImplementationOnce(() => { throw new Error('quota') })
    fireEvent.click(restoreProject)
    expect(dialog.getByRole('alert').textContent).toContain('列表未更改')
    expect(loadHiddenEntries().map((entry) => entry.id)).toEqual(['second', 'sample'])
    fireEvent.click(restoreProject)
    expect(dialog.queryByRole('alert')).toBeNull()
    fireEvent.click(dialog.getByRole('button', { name: '关闭已隐藏' }))
    fireEvent.click(sidebar().getByRole('button', { name: '示例项目' }))
    await sidebar().findByText('这个项目在本时段的会话均已隐藏。')
    fireEvent.click(recovery())
    const reopened = within(screen.getByRole('dialog', { name: '已隐藏' }))
    fireEvent.click(reopened.getByRole('button', { name: `恢复会话：${second.title}` }))
    fireEvent.click(reopened.getByRole('button', { name: '关闭已隐藏' }))
    expect(await sidebar().findByRole('button', { name: second.title })).toBeTruthy()
  })
})

const openWhy = async () => {
  fireEvent.click(await screen.findByRole('tab', { name: '习惯诊断' }))
  const why = await screen.findByRole('button', { name: '为什么？' }) as HTMLButtonElement
  await waitFor(() => expect(why.disabled).toBe(false))
  fireEvent.click(why)
  return screen.findByRole('dialog', { hidden: true })
}

describe('AI 协作复盘', () => {
  it('展开项目，选同名对话后显示逐轮诊断', async () => {
    const date = Date.UTC(2026, 10, 18, 12)
    const group: CoachSnapshot = { ...sample, project: 'sample', conversations: [
      { id: 'first', title: '排查构建问题', createdAt: date, updatedAt: date + 200 },
      { id: 'second', title: '排查构建问题', createdAt: date, updatedAt: date + 100 },
    ] }
    request.mockResolvedValueOnce(sample).mockResolvedValueOnce(group).mockResolvedValueOnce({
      ...group, conversation: 'second', totalSessions: 1, tools: [{ name: 'Write', count: 5 }], totalToolCalls: 5,
    }).mockResolvedValueOnce(sample)
    insights.mockImplementation(async (_d, _p, conversation) => ({
      ...deep, conversation,
      turns: conversation ? [{ index: 1, at: date, excerpt: '修一下', chars: 3, tools: 0, lines: 0, outputTokens: 0, elapsedMs: null, flags: [{ code: 'short', label: '过短', tip: '补上范围。' }] }] : [],
    }))
    render(<CoachView />)
    expect(screen.getByRole('status').textContent).toContain('正在统计本机会话')
    expect(await screen.findByRole('heading', { name: '全部会话', level: 1 })).toBeTruthy()
    expect(await screen.findByText('每日会话')).toBeTruthy()
    expect(request).toHaveBeenLastCalledWith(7, null, null)
    const nav = within(screen.getByRole('navigation', { name: '项目与对话' }))
    const folder = nav.getByRole('button', { name: /示例项目/ })
    fireEvent.click(folder)
    expect(folder.getAttribute('aria-expanded')).toBe('true')
    expect(request).toHaveBeenLastCalledWith(7, 'sample', null)
    const entries = await nav.findAllByRole('button', { name: /排查构建问题/ })
    expect(entries).toHaveLength(2)
    fireEvent.click(entries[1])
    expect(await screen.findByRole('tab', { name: '本对话', selected: true })).toBeTruthy()
    expect(await screen.findByRole('heading', { name: '逐轮诊断' })).toBeTruthy()
    expect(screen.getByText('补上范围。')).toBeTruthy()
    expect(request).toHaveBeenLastCalledWith(7, 'sample', 'second')
    expect(insights).toHaveBeenLastCalledWith(7, 'sample', 'second')
    expect(nav.getByRole('button', { name: '全部会话' }).textContent).toContain('3')
    fireEvent.click(nav.getByRole('button', { name: '全部会话' }))
    expect(await screen.findByRole('heading', { name: '全部会话', level: 1 })).toBeTruthy()
    expect(screen.queryByRole('tab', { name: '本对话' })).toBeNull()
  })

  it('从繁忙状态刷新，并区分空结果', async () => {
    request.mockRejectedValueOnce('database_busy').mockResolvedValueOnce({ ...sample, totalSessions: 0, daily: [] })
    render(<CoachView />)
    expect((await screen.findByRole('alert')).textContent).toContain('正忙')
    fireEvent.click(screen.getByRole('button', { name: '刷新统计' }))
    expect(await screen.findByRole('heading', { name: '这段时间没有会话' })).toBeTruthy()
    expect(screen.getByTestId('empty-period')).toBeTruthy()
  })

  it('切换时段后丢弃上一请求的迟到响应', async () => {
    let resolveFirst!: (response: CoachSnapshot) => void
    request.mockImplementationOnce(() => new Promise((resolve) => { resolveFirst = resolve }))
    request.mockResolvedValueOnce({ ...sample, days: 30, totalSessions: 0, daily: [] })
    render(<CoachView />)
    fireEvent.click(screen.getByRole('button', { name: '最近 30 天' }))
    await screen.findByRole('heading', { name: '这段时间没有会话' })
    resolveFirst(sample)
    await waitFor(() => expect(screen.queryByText('每日会话')).toBeNull())
    expect(request).toHaveBeenLastCalledWith(30, null, null)
  })

  it('习惯诊断：「为什么」先预览，只发送保留的片段', async () => {
    request.mockResolvedValue(sample)
    vi.mocked(coachApi.prepare).mockResolvedValue({ id: 'p1', host: 'x', model: 'm', chars: 10, needsConfirm: true, sections: [
      { id: 'rule', label: '触发的规则', text: '提示过短', removable: false },
      { id: 'evidence-0', label: '证据 1', text: '修一下', removable: true },
    ] })
    vi.mocked(coachApi.send).mockResolvedValue({ kind: 'explain', data: { why: '提示太短，AI 只能猜。', howTo: ['写清范围'], example: '只改 a.ts' } })
    render(<CoachView />)
    const dialog = await openWhy()
    expect(screen.getByText('88')).toBeTruthy()
    expect(coachApi.send).not.toHaveBeenCalled()
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /证据 1/, hidden: true }))
    fireEvent.click(within(dialog).getByRole('button', { name: '发送', hidden: true }))
    await waitFor(() => expect(coachApi.send).toHaveBeenCalledWith('p1', ['rule']))
    expect(await screen.findByText('提示太短，AI 只能猜。')).toBeTruthy()
  })

  it('取消预览会丢弃待发送内容', async () => {
    request.mockResolvedValue(sample)
    vi.mocked(coachApi.prepare).mockResolvedValue({ id: 'p2', host: 'x', model: 'm', chars: 1, needsConfirm: true, sections: [{ id: 'rule', label: 'r', text: 't', removable: false }] })
    render(<CoachView />)
    const dialog = await openWhy()
    fireEvent.click(within(dialog).getByRole('button', { name: '取消', hidden: true }))
    await waitFor(() => expect(coachApi.discard).toHaveBeenCalledWith('p2'))
    expect(coachApi.send).not.toHaveBeenCalled()
  })

  it('未配置模型时显示离线提示，AI 按钮不可用，并能打开模型设置', async () => {
    vi.mocked(modelApi.get).mockResolvedValue({ ...configured, endpoint: '', model: '', hasKey: false, configured: false, endpointHost: '' })
    request.mockResolvedValue(sample)
    render(<CoachView />)
    expect(await screen.findByTestId('whale-offline')).toBeTruthy()
    const side = within(screen.getByRole('complementary', { name: '范围与设置' }))
    fireEvent.click(side.getByRole('button', { name: '配置模型' }))
    expect(coachApi.openSettings).toHaveBeenCalledOnce()
    fireEvent.click(screen.getByRole('tab', { name: '习惯诊断' }))
    expect((await screen.findByRole('button', { name: '为什么？' }) as HTMLButtonElement).disabled).toBe(true)
  })

  it('综合分只平均已评估分组，下一步取最高严重度', async () => {
    request.mockResolvedValue(sample)
    const custom: CoachInsights = {
      ...deep,
      groups: [
        { id: 'prompt', name: '提示词质量', score: 80, triggered: 0, evaluated: 2 },
        { id: 'hygiene', name: '会话习惯', score: 60, triggered: 1, evaluated: 1 },
        { id: 'review', name: '代码把关', score: 0, triggered: 0, evaluated: 0 },
        { id: 'tools', name: '工具与模型', score: 40, triggered: 0, evaluated: 1 },
        { id: 'context', name: '上下文管理', score: 100, triggered: 0, evaluated: 1 },
      ],
      findings: [
        { ...lazy, id: 'medium', title: '中等触发', severity: 'medium', metric: '短提示 6/10（60%）' },
        { ...lazy, id: 'high', title: '最高严重', severity: 'high', metric: '压缩 9 次' },
        { ...lazy, id: 'low', title: '轻微触发', severity: 'low', metric: '中断 2 次' },
      ],
    }
    insights.mockResolvedValue(custom)
    render(<CoachView />)
    const score = await screen.findByRole('group', { name: '综合分 70 分，五组平均' })
    expect(score.textContent).toContain('70')
    const next = await screen.findByRole('region', { name: '下一步要改' })
    expect(within(next).getByRole('heading', { name: '最高严重' })).toBeTruthy()
    expect(within(next).getByText('压缩 9 次')).toBeTruthy()
    const watch = screen.getByRole('region', { name: '还要留意' })
    expect(within(watch).getByText('中等触发')).toBeTruthy()
    expect(within(watch).getByText('轻微触发')).toBeTruthy()
    expect(within(watch).queryByText('最高严重')).toBeNull()
  })

  it('分页支持方向键切换并移动焦点', async () => {
    request.mockResolvedValue(sample)
    render(<CoachView />)
    const overview = await screen.findByRole('tab', { name: '概览' })
    overview.focus()
    fireEvent.keyDown(overview, { key: 'ArrowRight' })
    await waitFor(() => expect(screen.getByRole('tab', { name: '提示词' }).getAttribute('aria-selected')).toBe('true'))
    await waitFor(() => expect(document.activeElement?.id).toBe('tab-prompts'))
    fireEvent.keyDown(document.activeElement as Element, { key: 'End' })
    await waitFor(() => expect(screen.getByRole('tab', { name: '模板库' }).getAttribute('aria-selected')).toBe('true'))
  })

  it('各分页都能渲染本地分析结果', async () => {
    request.mockResolvedValue(sample)
    render(<CoachView />)
    const checks: [string, string | RegExp][] = [
      ['提示词', '长度分布'], ['上下文与成本', '工具失败'], ['节奏', '心流'], ['产出', '语言占比'], ['学习', '练习题'],
    ]
    for (const [tab, heading] of checks) {
      fireEvent.click(await screen.findByRole('tab', { name: tab }))
      expect(await screen.findByRole('heading', { name: heading })).toBeTruthy()
    }
    fireEvent.click(screen.getByRole('tab', { name: '技能发现' }))
    expect(await screen.findByRole('heading', { name: '还没有可以固定的做法' })).toBeTruthy()
    expect(screen.getByTestId('empty-skills')).toBeTruthy()
  })
})
