// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { loadHiddenEntries, saveHiddenEntries, VISIBILITY_KEY } from './hiddenEntries'

const project = { kind: 'project', id: 'project-id', label: '示例项目' } as const
const conversation = { kind: 'conversation', id: 'conversation-id', label: '示例会话', projectName: '示例项目', createdAt: 12 } as const

afterEach(() => { vi.restoreAllMocks(); localStorage.removeItem(VISIBILITY_KEY) })

describe('复盘侧栏偏好', () => {
  it('按类型和 ID 读写，只保留恢复需要的显示字段', () => {
    saveHiddenEntries([project, conversation, { ...conversation, id: 'another', label: conversation.label }])
    expect(loadHiddenEntries()).toEqual([project, conversation, { ...conversation, id: 'another', label: conversation.label }])
    localStorage.setItem(VISIBILITY_KEY, JSON.stringify([
      { ...project, rawPath: 'not exposed' }, { ...project, label: '旧名称' }, null, 42,
      { ...conversation, label: 42 }, { ...conversation, createdAt: 1e16 }, conversation,
      { ...project, kind: 'unknown' },
    ]))
    expect(loadHiddenEntries()).toEqual([project, conversation])
  })

  it('损坏、错误结构或无法读取时回退到未隐藏', () => {
    localStorage.setItem(VISIBILITY_KEY, '{broken')
    expect(loadHiddenEntries()).toEqual([])
    localStorage.setItem(VISIBILITY_KEY, '{}')
    expect(loadHiddenEntries()).toEqual([])
    vi.spyOn(Storage.prototype, 'getItem').mockImplementationOnce(() => { throw new Error('blocked') })
    expect(loadHiddenEntries()).toEqual([])
  })
})
