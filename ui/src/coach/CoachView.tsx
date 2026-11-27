import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react'
import { SeaAmbient } from '@/components/SeaAmbient'
import { loadHiddenEntries, saveHiddenEntries, type HiddenEntry } from './hiddenEntries'
import { HiddenSidebarDialog, SidebarContextMenu, type SidebarMenuTarget } from './SidebarVisibility'
import { coachApi, getCoachSnapshot, modelApi } from '@/shell/ipc'
import {
  ContextTab, ConversationReview, DiagnosisTab, LearnTab, OutputTab, OverviewTab,
  PromptsTab, RhythmTab, SkillsTab, TemplatesTab, type TabProps,
} from './tabs'
import { EmptyState, Icon, clock, formatSpan } from './shared'
import type { CoachConversation, CoachDays, CoachInsights, CoachSnapshot, Evidence, TemplateInput } from './types'
import whale from '@/pet/sprites/whale.png'
import './coach.css'

const TABS = [
  { id: 'overview', label: '概览' },
  { id: 'prompts', label: '提示词' },
  { id: 'diagnosis', label: '习惯诊断' },
  { id: 'context', label: '上下文与成本' },
  { id: 'rhythm', label: '节奏' },
  { id: 'output', label: '产出' },
  { id: 'skills', label: '技能发现' },
  { id: 'learn', label: '学习' },
  { id: 'templates', label: '模板库' },
] as const
type TabId = (typeof TABS)[number]['id'] | 'review'

const PROMPT_TABS = new Set<TabId>(['prompts', 'diagnosis', 'context', 'rhythm', 'output'])
const listDate = new Intl.DateTimeFormat('zh-CN', { month: 'numeric', day: 'numeric' })

const messageFor = (error: unknown) => {
  switch (error) {
    case 'database_missing': return '未找到 ZCode 会话库。先在此设备上用 ZCode 发起一次会话，再刷新。'
    case 'database_busy': return 'ZCode 会话库正忙，请稍后刷新。'
    case 'database_incompatible': return '当前 ZCode 会话库格式暂未支持。'
    case 'invalid_project': return '当前时段已找不到这个项目，请切回全部会话。'
    case 'invalid_conversation': return '当前时段已找不到这条对话，请返回项目或全部会话。'
    default: return '暂时无法读取 ZCode 会话统计，请刷新重试。'
  }
}

const isNarrowWindow = () => {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false
  return window.matchMedia('(max-width: 800px)').matches
}

export function CoachView() {
  const [days, setDays] = useState<CoachDays>(7)
  const [project, setProject] = useState<string | null>(null)
  const [conversation, setConversation] = useState<string | null>(null)
  const [expanded, setExpanded] = useState<string | null>(null)
  const [drawerOpen, setDrawerOpen] = useState(false)
  const [narrow, setNarrow] = useState(isNarrowWindow)
  const [revision, setRevision] = useState(0)
  const [result, setResult] = useState<{ key: string; snapshot: CoachSnapshot } | { key: string; error: string }>()
  const [insights, setInsights] = useState<{ key: string; data?: CoachInsights; error?: string }>()
  const [tab, setTab] = useState<TabId>('overview')
  const [groupFilter, setGroupFilter] = useState<string | null>(null)
  const [focusFinding, setFocusFinding] = useState<string | null>(null)
  const [aiReady, setAiReady] = useState(false)
  const [toast, setToast] = useState<string>()
  const [refreshing, setRefreshing] = useState(false)
  const [loadedAt, setLoadedAt] = useState('—')
  const [navigation, setNavigation] = useState<Pick<CoachSnapshot, 'days' | 'project' | 'projects' | 'conversations'>>()
  const [rangeTotals, setRangeTotals] = useState<Partial<Record<CoachDays, number>>>({})
  const [hiddenEntries, setHiddenEntries] = useState(loadHiddenEntries)
  const [sidebarMenu, setSidebarMenu] = useState<SidebarMenuTarget>()
  const [hiddenDialogOpen, setHiddenDialogOpen] = useState(false)
  const [visibilityError, setVisibilityError] = useState<string>()
  const allNode = useRef<HTMLButtonElement>(null)
  const hiddenButton = useRef<HTMLButtonElement>(null)
  const refreshingRef = useRef(false)

  const dismissSidebarMenu = useCallback((returnFocus: boolean) => {
    if (returnFocus) sidebarMenu?.trigger.focus({ preventScroll: true })
    setSidebarMenu(undefined)
  }, [sidebarMenu])

  const requestKey = `${days}/${project ?? ''}/${conversation ?? ''}/${revision}`
  const current = result?.key === requestKey ? result : undefined
  const snapshot = current && 'snapshot' in current ? current.snapshot : undefined
  const error = current && 'error' in current ? current.error : undefined
  const projects = navigation?.days === days ? navigation.projects : []
  const conversations = navigation?.days === days && navigation.project === project ? navigation.conversations : []
  const conversationsReady = navigation?.days === days && navigation.project === project
  const hiddenProjects = new Set(hiddenEntries.filter((entry) => entry.kind === 'project').map((entry) => entry.id))
  const hiddenConversations = new Set(hiddenEntries.filter((entry) => entry.kind === 'conversation').map((entry) => entry.id))
  const visibleProjects = projects.filter((entry) => !hiddenProjects.has(entry.id))
  const visibleConversations = conversations.filter((entry) => !hiddenConversations.has(entry.id))
  const allSessions = rangeTotals[days] ?? (project === null && conversation === null ? snapshot?.totalSessions : undefined)
  const projectName = projects.find((entry) => entry.id === project)?.name
  const selected = snapshot?.conversations.find((entry) => entry.id === snapshot.conversation)
  const selectedFromNav = conversations.find((entry) => entry.id === conversation)
  const scopeTitle = conversation
    ? selected?.title ?? selectedFromNav?.title ?? '本对话'
    : project ? projectName ?? project : '全部会话'
  const activeTab: TabId = tab === 'review' && !conversation ? 'overview' : tab
  const deep = insights?.key === requestKey ? insights : undefined
  const rangeLabel = `最近 ${days} 天`
  const span = snapshot ? formatSpan(snapshot.daily) : '—'

  useEffect(() => {
    let ignore = false
    getCoachSnapshot(days, project, conversation).then((data) => {
      if (ignore) return
      // 选中单条对话时后端只返回这条对话的统计，用它覆盖导航会让项目计数变成 1；导航保持上一次范围级数据。
      if (!data.conversation) setNavigation({ days: data.days, project: data.project, projects: data.projects, conversations: data.conversations })
      if (data.project === null && data.conversation === null) {
        setRangeTotals((previous) => ({ ...previous, [data.days]: data.totalSessions }))
      }
      setResult({ key: requestKey, snapshot: data })
      setLoadedAt(clock.format(new Date()))
      if (refreshingRef.current) {
        refreshingRef.current = false
        setRefreshing(false)
        setToast('统计已刷新。')
      }
    }).catch((err: unknown) => {
      if (ignore) return
      setResult({ key: requestKey, error: messageFor(err) })
      if (refreshingRef.current) {
        refreshingRef.current = false
        setRefreshing(false)
      }
    })
    return () => { ignore = true }
  }, [days, project, conversation, requestKey])

  // Deeper analysis loads separately so the navigation and trend stay fast.
  useEffect(() => {
    let ignore = false
    coachApi.insights(days, project, conversation).then((data) => {
      if (!ignore) setInsights({ key: requestKey, data })
    }).catch((err: unknown) => {
      if (!ignore) setInsights({ key: requestKey, error: messageFor(err) })
    })
    return () => { ignore = true }
  }, [days, project, conversation, requestKey])

  // The settings window can change the model at any time; re-check when this window regains focus.
  useEffect(() => {
    const check = () => { modelApi.get().then((model) => setAiReady(model.configured)).catch(() => setAiReady(false)) }
    check()
    window.addEventListener('focus', check)
    return () => window.removeEventListener('focus', check)
  }, [])

  useEffect(() => {
    if (!toast) return
    const timer = window.setTimeout(() => setToast(undefined), 3200)
    return () => window.clearTimeout(timer)
  }, [toast])

  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return
    const query = window.matchMedia('(max-width: 800px)')
    const update = () => {
      setNarrow(query.matches)
      if (!query.matches) setDrawerOpen(false)
    }
    update()
    query.addEventListener('change', update)
    return () => query.removeEventListener('change', update)
  }, [])

  useEffect(() => {
    if (!drawerOpen || hiddenDialogOpen) return
    const close = (event: globalThis.KeyboardEvent) => { if (event.key === 'Escape') setDrawerOpen(false) }
    window.addEventListener('keydown', close)
    return () => window.removeEventListener('keydown', close)
  }, [drawerOpen, hiddenDialogOpen])

  useEffect(() => {
    if (tab === 'review' && !conversation) setTab('overview')
  }, [tab, conversation])

  const openSettings = () => {
    void coachApi.openSettings().catch(() => setToast('暂时无法打开模型设置。'))
  }

  const saveTemplate = async (input: TemplateInput) => {
    try {
      await coachApi.saveTemplate(input)
      setToast('已存入模板库。')
    } catch (err) {
      setToast('保存模板失败。')
      throw err
    }
  }

  const clearDiagnosis = () => {
    setGroupFilter(null)
    setFocusFinding(null)
  }

  const showAll = () => {
    setConversation(null)
    setProject(null)
    setExpanded(null)
    clearDiagnosis()
    if (tab === 'review') setTab('overview')
  }

  const showGroup = (id: string) => {
    if (project === id && conversation === null && expanded === id) {
      setExpanded(null)
      return
    }
    setExpanded(id)
    setProject(id)
    setConversation(null)
    clearDiagnosis()
    if (tab === 'review') setTab('overview')
  }

  const sidebarActions = (entry: HiddenEntry) => ({
    'aria-haspopup': 'menu' as const,
    onContextMenu: (event: MouseEvent<HTMLButtonElement>) => {
      event.preventDefault()
      openSidebarMenu(entry, event.currentTarget, event.clientX, event.clientY, false)
    },
    onKeyDown: (event: KeyboardEvent<HTMLButtonElement>) => {
      if (event.key !== 'ContextMenu' && !(event.shiftKey && event.key === 'F10')) return
      event.preventDefault()
      const rect = event.currentTarget.getBoundingClientRect()
      openSidebarMenu(entry, event.currentTarget, rect.left, rect.bottom, true)
    },
  })

  const openSidebarMenu = (entry: HiddenEntry, trigger: HTMLButtonElement, x: number, y: number, keyboard: boolean) => {
    setVisibilityError(undefined)
    setSidebarMenu({ entry, trigger, x, y, keyboard })
  }

  const updateVisibility = (entries: HiddenEntry[]) => {
    try {
      saveHiddenEntries(entries)
    } catch {
      setVisibilityError('无法保存侧栏设置，列表未更改。')
      return false
    }
    setHiddenEntries(entries)
    setVisibilityError(undefined)
    return true
  }

  const hideSidebarEntry = () => {
    if (!sidebarMenu) return
    const { entry, trigger } = sidebarMenu
    if (!updateVisibility([...hiddenEntries, entry])) {
      dismissSidebarMenu(true)
      return
    }
    dismissSidebarMenu(false)
    const focusTarget = entry.kind === 'conversation'
      ? trigger.closest('li')?.querySelector<HTMLButtonElement>('.coach-node') ?? allNode.current
      : allNode.current
    focusTarget?.focus({ preventScroll: true })
    if (entry.kind === 'project' && project === entry.id) showAll()
    if (entry.kind === 'conversation' && conversation === entry.id) {
      setConversation(null)
      setTab('overview')
      clearDiagnosis()
    }
    setToast(entry.kind === 'project' ? '已隐藏项目分组。' : '已隐藏会话。')
  }

  const restoreSidebarEntry = (entry: HiddenEntry) =>
    updateVisibility(hiddenEntries.filter((item) => item.id !== entry.id || item.kind !== entry.kind))

  const selectConversation = (session: CoachConversation, owner: string | null = project) => {
    if (!owner) return
    setExpanded(owner)
    setProject(owner)
    setConversation(session.id)
    setTab('review')
    setDrawerOpen(false)
    clearDiagnosis()
  }

  const openEvidence = (item: Evidence) => {
    setExpanded(item.project)
    setProject(item.project)
    setConversation(item.conversation)
    setTab('review')
    setDrawerOpen(false)
    clearDiagnosis()
  }

  const selectTab = (id: TabId) => {
    setTab(id)
    if (id === 'diagnosis') clearDiagnosis()
  }

  const goDiagnosis = (group: string | null) => {
    setGroupFilter(group)
    setFocusFinding(null)
    setTab('diagnosis')
  }

  const focusFindingInDiagnosis = (id: string) => {
    setGroupFilter(null)
    setFocusFinding(id)
    setTab('diagnosis')
  }

  const refresh = () => {
    if (refreshing) return
    refreshingRef.current = true
    setRefreshing(true)
    setRevision((value) => value + 1)
  }

  const tabItems: { id: TabId; label: string }[] = conversation
    ? [{ id: 'review', label: '本对话' }, ...TABS]
    : [...TABS]

  const onTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const keys = ['ArrowLeft', 'ArrowRight', 'Home', 'End']
    if (!keys.includes(event.key)) return
    event.preventDefault()
    const ids = tabItems.map((item) => item.id)
    const index = ids.indexOf(activeTab)
    let next = activeTab
    if (event.key === 'ArrowLeft') next = ids[(index - 1 + ids.length) % ids.length]
    if (event.key === 'ArrowRight') next = ids[(index + 1) % ids.length]
    if (event.key === 'Home') next = ids[0]
    if (event.key === 'End') next = ids[ids.length - 1]
    setTab(next)
    window.setTimeout(() => document.getElementById(`tab-${next}`)?.focus(), 0)
  }

  const periods = <div className="coach-seg" role="group" aria-label="统计时段">
    {([7, 30] as const).map((range) => <button key={range} type="button" aria-pressed={range === days} onClick={() => {
      if (range === days) return
      showAll()
      setDays(range)
    }}>最近 {range} 天</button>)}
  </div>

  const tabProps = (data: CoachInsights): TabProps => ({
    data,
    days,
    project,
    aiReady,
    onOpen: openEvidence,
    onSaveTemplate: saveTemplate,
    onConfigure: openSettings,
    onToast: setToast,
  })

  const renderTab = () => {
    if (!deep?.data) return null
    const props = tabProps(deep.data)
    switch (activeTab) {
      case 'review': return conversation
        ? <ConversationReview {...props} conversation={conversation} projectName={projectName} updatedAt={selected?.updatedAt} />
        : null
      case 'prompts': return <PromptsTab {...props} />
      case 'diagnosis': return <DiagnosisTab {...props} filter={groupFilter} onFilter={setGroupFilter} focusFinding={focusFinding} />
      case 'context': return <ContextTab {...props} />
      case 'rhythm': return <RhythmTab {...props} />
      case 'output': return <OutputTab {...props} />
      case 'skills': return <SkillsTab {...props} />
      case 'learn': return <LearnTab {...props} />
      default: return null
    }
  }

  const noPrompts = deep?.data && PROMPT_TABS.has(activeTab) && deep.data.prompts.count === 0

  return (
    <main className="coach coach-app">
      <SeaAmbient />
      {narrow && <header className="coach-topbar">
        <img className="coach-whale-mini" src={whale} alt="" />
        <span className="coach-topbar-name">AI 协作复盘</span>
        {periods}
        <button type="button" className="coach-scope-btn" aria-controls="coach-side" aria-expanded={drawerOpen}
          aria-label={`切换范围，当前 ${scopeTitle}`} onClick={() => setDrawerOpen((open) => !open)}>
          <Icon name="folder" /><span>{scopeTitle}</span>
        </button>
      </header>}

      <div className="coach-side-scrim" data-open={drawerOpen} aria-hidden="true" onClick={() => setDrawerOpen(false)} />

      <aside id="coach-side" className="coach-side" data-open={drawerOpen} aria-label="范围与设置">
        <div className="coach-side-head">
          <div className="coach-app-name">
            <span>AI 协作复盘</span>
            <button type="button" className="coach-drawer-close" aria-label="收起范围面板" onClick={() => setDrawerOpen(false)}><Icon name="x" /></button>
          </div>
          <div className="coach-app-sub">只读分析本机 ZCode 会话</div>
          {periods}
        </div>
        <div className="coach-tree-label"><span>范围</span><span>对话数</span></div>
        <nav id="coach-projects" className="coach-tree" aria-label="项目与对话">
          <button ref={allNode} type="button" className="coach-node coach-node--all" aria-current={project === null && !conversation ? 'true' : undefined} onClick={showAll}>
            <Icon name="layers" />
            <span className="coach-node-name">全部会话</span>
            <span className="coach-node-count" aria-hidden="true">{allSessions ?? ''}</span>
          </button>
          <ul className="coach-tree-list">
            {visibleProjects.map((entry) => <li key={entry.id}>
              <button type="button" className="coach-node" aria-expanded={expanded === entry.id}
                aria-current={project === entry.id && conversation === null ? 'true' : undefined}
                {...sidebarActions({ kind: 'project', id: entry.id, label: entry.name })}
                title={entry.name} onClick={() => showGroup(entry.id)}>
                <Icon name="chev" className="coach-node-chev" />
                <span className="coach-node-name">{entry.name}</span>
                <span className="coach-node-count" aria-hidden="true">{entry.sessionCount}</span>
              </button>
              {expanded === entry.id && <div className="coach-convs" role="group" aria-label={`${entry.name} 的对话`}>
                {visibleConversations.length > 0
                  ? visibleConversations.map((session) => <button key={session.id} type="button" className="coach-conv"
                    aria-current={conversation === session.id ? 'true' : undefined} title={session.title}
                    {...sidebarActions({ kind: 'conversation', id: session.id, label: session.title, projectName: entry.name, createdAt: session.createdAt })}
                    onClick={() => selectConversation(session, entry.id)}>
                    <span className="coach-node-name">{session.title}</span>
                    <span className="coach-conv-date" aria-hidden="true">{listDate.format(session.updatedAt)}</span>
                  </button>)
                  : conversationsReady
                    ? <p className="coach-conv-more">{conversations.length ? '这个项目在本时段的会话均已隐藏。' : '这个项目在本时段没有对话。'}</p>
                    : <p className="coach-conv-more">正在加载对话…</p>}
              </div>}
            </li>)}
          </ul>
        </nav>
        <div className="coach-side-foot">
          <img className="coach-whale" src={whale} alt="" />
          <div className="coach-side-actions">
            <button ref={hiddenButton} type="button" className="coach-quiet" aria-haspopup="dialog" onClick={() => {
              setVisibilityError(undefined)
              setHiddenDialogOpen(true)
            }}>
              <Icon name="eyeOff" /><span>已隐藏</span>
              {hiddenEntries.length > 0 && <span className="coach-hidden-count" aria-label={`${hiddenEntries.length} 项`}>{hiddenEntries.length}</span>}
            </button>
            <button type="button" className="coach-quiet" onClick={openSettings} title={aiReady ? '打开模型设置' : 'AI 功能需要先配置模型'}>
              <Icon name="sliders" /><span>{aiReady ? '模型设置' : '配置模型'}</span>
              <span className={`coach-dot${aiReady ? '' : ' coach-dot--off'}`} aria-hidden="true" />
            </button>
            <button type="button" className="coach-quiet" disabled={!current || refreshing} title={loadedAt === '—' ? undefined : `上次更新 ${loadedAt}`} onClick={refresh}>
              <Icon name="refresh" className={refreshing ? 'coach-spin' : undefined} />
              <span>{refreshing ? '正在刷新…' : '刷新统计'}</span>
            </button>
          </div>
        </div>
      </aside>

      <section className="coach-main" aria-busy={!current}>
        <div className="coach-main-head">
          <div>
            <div className="coach-crumb">
              {project === null
                ? <span>范围</span>
                : <>
                  <button type="button" onClick={showAll}>全部会话</button>
                  <span aria-hidden="true">/</span>
                  {conversation
                    ? <button type="button" onClick={() => { setConversation(null); setTab('overview'); clearDiagnosis() }}>{projectName ?? project}</button>
                    : <span>{projectName ?? project}</span>}
                </>}
            </div>
            <h1>{scopeTitle}</h1>
          </div>
          <div className="coach-head-meta">
            <span>{rangeLabel} · <span className="num">{span}</span> · 更新于 <span className="num">{loadedAt}</span></span>
            <span className="coach-tag">本机数据</span>
          </div>
        </div>

        <div className="coach-tabs" role="tablist" aria-label="复盘内容">
          {tabItems.map((item) => <button
            key={item.id}
            type="button"
            role="tab"
            id={`tab-${item.id}`}
            aria-selected={activeTab === item.id}
            aria-controls="coach-panel"
            tabIndex={activeTab === item.id ? 0 : -1}
            className={`coach-tab${item.id === 'review' ? ' coach-tab--conv' : ''}`}
            onClick={() => selectTab(item.id)}
            onKeyDown={onTabKeyDown}
          >{item.id === 'review' && <span className="coach-pip" aria-hidden="true" />}{item.label}</button>)}
        </div>

        <div id="coach-panel" role="tabpanel" aria-labelledby={`tab-${activeTab}`} className="coach-panel">
          {activeTab === 'templates'
            ? <TemplatesTab aiReady={aiReady} />
            : <>
              {!current && <p className="coach-state" role="status">正在统计本机会话…</p>}
              {error && <p className="coach-state coach-state--error" role="alert">{error}</p>}
              {snapshot?.totalSessions === 0 && <div className="coach-pad">
                <EmptyState kind="period" title="这段时间没有会话" description="切换统计时段，查看其他会话。" />
              </div>}
              {snapshot && snapshot.totalSessions > 0 && <>
                {deep?.error && <p className="coach-state coach-state--error" role="alert">{deep.error}</p>}
                {activeTab === 'overview' && <OverviewTab
                  snapshot={snapshot}
                  data={deep?.data}
                  days={days}
                  project={project}
                  aiReady={aiReady}
                  onConfigure={openSettings}
                  onToast={setToast}
                  onGoDiagnosis={goDiagnosis}
                  onFocusFinding={focusFindingInDiagnosis}
                />}
                {activeTab !== 'overview' && !deep && <p className="coach-state" role="status">正在分析提示与用量…</p>}
                {noPrompts && <p className="coach-state" role="status">这个范围内没有你输入的提示。</p>}
                {!noPrompts && renderTab()}
              </>}
            </>}
        </div>

        <footer className="coach-foot">数据来自本机 ZCode · 只读分析 · 子代理会话不计入 · 规则改编自 Microsoft AI Engineering Coach（MIT）</footer>
      </section>

      {sidebarMenu && <SidebarContextMenu target={sidebarMenu} onHide={hideSidebarEntry} onDismiss={dismissSidebarMenu} />}
      {hiddenDialogOpen && <HiddenSidebarDialog entries={hiddenEntries} error={visibilityError} onRestore={restoreSidebarEntry}
        onDismiss={() => {
          setHiddenDialogOpen(false)
          setVisibilityError(undefined)
          hiddenButton.current?.focus({ preventScroll: true })
        }} />}
      {!hiddenDialogOpen && visibilityError && <p className="coach-visibility-error" role="alert">{visibilityError}</p>}
      {toast && <p className="coach-toast" role="status">{toast}</p>}
    </main>
  )
}
