// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { modelApi } from '@/shell/ipc'
import { SettingsView } from './SettingsView'
import type { ModelSettings } from './types'

vi.mock('@/shell/ipc', () => ({ modelApi: { get: vi.fn(), save: vi.fn(), test: vi.fn() } }))
const stored: ModelSettings = { endpoint: 'https://api.example.com/v1', model: 'm1', temperature: 0.3, timeoutSecs: 60, useSystemProxy: false, previewBeforeSend: true, hasKey: true, configured: true, endpointHost: 'api.example.com' }

beforeEach(() => { vi.mocked(modelApi.get).mockResolvedValue(stored) })
afterEach(() => { cleanup(); vi.clearAllMocks() })

describe('模型设置', () => {
  it('载入已保存的设置，留空密钥不覆盖原密钥', async () => {
    vi.mocked(modelApi.save).mockResolvedValue(stored)
    render(<SettingsView />)
    expect(await screen.findByDisplayValue('https://api.example.com/v1')).toBeTruthy()
    const key = screen.getByLabelText(/^API 密钥/) as HTMLInputElement
    expect(key.value).toBe('')
    expect(key.placeholder).toContain('已保存')
    fireEvent.change(screen.getByLabelText(/^模型名称/), { target: { value: 'm2' } })
    fireEvent.click(screen.getByRole('button', { name: '保存' }))
    await waitFor(() => expect(modelApi.save).toHaveBeenCalledWith(expect.objectContaining({ model: 'm2', apiKey: undefined, clearKey: false })))
    expect((await screen.findByRole('status')).textContent).toContain('已保存')
  })

  it('测试连接显示结果，失败时给出可操作的说明', async () => {
    vi.mocked(modelApi.test).mockResolvedValueOnce({ latencyMs: 1200, reply: 'OK', model: 'm1' }).mockRejectedValueOnce('unauthorized')
    render(<SettingsView />)
    await screen.findByDisplayValue('m1')
    fireEvent.change(screen.getByLabelText(/^API 密钥/), { target: { value: 'sk-new' } })
    fireEvent.click(screen.getByRole('button', { name: '测试连接' }))
    expect((await screen.findByRole('status')).textContent).toContain('连接成功')
    expect(modelApi.test).toHaveBeenCalledWith(expect.objectContaining({ apiKey: 'sk-new' }))
    fireEvent.click(screen.getByRole('button', { name: '测试连接' }))
    expect((await screen.findByRole('alert')).textContent).toContain('密钥无效')
  })

  it('保存失败时显示原因', async () => {
    vi.mocked(modelApi.save).mockRejectedValue('invalid_endpoint')
    render(<SettingsView />)
    await screen.findByDisplayValue('m1')
    fireEvent.click(screen.getByRole('button', { name: '保存' }))
    expect((await screen.findByRole('alert')).textContent).toContain('https://')
  })
})
