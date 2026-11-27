// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { coachApi } from '@/shell/ipc'
import { TemplatesTab } from './tabs'
import type { Template } from './types'

vi.mock('@/shell/ipc', () => ({
  coachApi: {
    templates: vi.fn(), saveTemplate: vi.fn(), deleteTemplate: vi.fn(async () => undefined), useTemplate: vi.fn(async () => undefined),
    exportTemplates: vi.fn(async () => '# 提示词模板'), importTemplates: vi.fn(async () => 1), prepare: vi.fn(), send: vi.fn(), discard: vi.fn(async () => undefined),
  },
}))

const item: Template = { id: 't1', title: '修 bug 开场', body: '目标：{问题}\n验收：测试通过', tags: ['修复'], source: '手动', createdAt: 1, updatedAt: 1, uses: 2 }

beforeEach(() => {
  vi.mocked(coachApi.templates).mockResolvedValue([item])
  Object.assign(navigator, { clipboard: { writeText: vi.fn(async () => undefined) } })
})
afterEach(() => { cleanup(); vi.clearAllMocks() })

describe('模板库', () => {
  it('列出、搜索、复制并记录使用次数', async () => {
    render(<TemplatesTab aiReady={false} />)
    expect(await screen.findByRole('heading', { name: '修 bug 开场' })).toBeTruthy()
    fireEvent.change(screen.getByRole('searchbox', { name: '搜索模板' }), { target: { value: '不存在' } })
    expect(screen.getByText('没有匹配的模板。')).toBeTruthy()
    fireEvent.change(screen.getByRole('searchbox', { name: '搜索模板' }), { target: { value: '修复' } })
    fireEvent.click(screen.getByRole('button', { name: '复制' }))
    await waitFor(() => expect(navigator.clipboard.writeText).toHaveBeenCalledWith(item.body))
    expect(coachApi.useTemplate).toHaveBeenCalledWith('t1')
  })

  it('新建模板时保存标题、正文和标签', async () => {
    vi.mocked(coachApi.saveTemplate).mockResolvedValue(item)
    render(<TemplatesTab aiReady={false} />)
    await screen.findByRole('heading', { name: '修 bug 开场' })
    fireEvent.click(screen.getByRole('button', { name: '新建' }))
    fireEvent.change(screen.getByLabelText('标题'), { target: { value: '审查' } })
    fireEvent.change(screen.getByLabelText('正文'), { target: { value: '改完跑测试' } })
    fireEvent.change(screen.getByLabelText(/标签/), { target: { value: '审查，测试' } })
    expect((screen.getByRole('button', { name: 'AI 优化' }) as HTMLButtonElement).disabled).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: '保存' }))
    await waitFor(() => expect(coachApi.saveTemplate).toHaveBeenCalledWith({ title: '审查', body: '改完跑测试', tags: ['审查', '测试'], source: '手动' }))
  })

  it('删除前确认', async () => {
    const confirm = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
    render(<TemplatesTab aiReady={false} />)
    await screen.findByRole('heading', { name: '修 bug 开场' })
    fireEvent.click(screen.getByRole('button', { name: '删除' }))
    expect(coachApi.deleteTemplate).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: '删除' }))
    await waitFor(() => expect(coachApi.deleteTemplate).toHaveBeenCalledWith('t1'))
    confirm.mockRestore()
  })

  it('空模板库显示插画', async () => {
    vi.mocked(coachApi.templates).mockResolvedValue([])
    render(<TemplatesTab aiReady={false} />)
    expect(await screen.findByTestId('empty-template')).toBeTruthy()
    expect(screen.getByRole('heading', { name: '模板库还是空的' })).toBeTruthy()
  })
})
