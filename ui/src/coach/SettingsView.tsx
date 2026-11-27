import { useEffect, useState, type FormEvent } from 'react'
import { SeaAmbient } from '@/components/SeaAmbient'
import { modelApi } from '@/shell/ipc'
import type { ConnectionReport, ModelSettings, ModelSettingsInput } from '@/coach/types'
import './coach.css'

export const modelErrorText = (error: unknown): string => {
  const code = typeof error === 'string' ? error : ''
  if (code.startsWith('http_')) return `模型服务返回错误（HTTP ${code.slice(5)}）。检查地址和模型名称。`
  switch (code) {
    case 'model_not_configured': return '还没有配置模型。'
    case 'invalid_endpoint': return '地址无效。远程服务必须用 https://；http:// 只允许本机地址。'
    case 'invalid_model': return '请填写模型名称。'
    case 'invalid_key': return '密钥格式不对：不能包含空格或换行。'
    case 'invalid_options': return '温度需在 0–2 之间，超时需在 5–300 秒之间。'
    case 'key_unavailable': return '无法读取已保存的密钥（可能换了 Windows 账户），请重新填写。'
    case 'storage_error': return '设置没保存上，请重试。'
    case 'timeout': return '连接超时。检查网络、代理或增加超时时间。'
    case 'network': return '连接不上模型服务。检查地址、网络和代理设置。'
    case 'redirect': return '服务要求跳转到其他地址，出于安全不会跟随。请直接填写最终地址。'
    case 'unauthorized': return '密钥无效或没有权限。'
    case 'rate_limited': return '请求太频繁或额度用完，稍后再试。'
    case 'bad_response': return '服务返回的内容无法识别，确认它兼容 OpenAI 的 /chat/completions 接口。'
    case 'truncated': return '模型在给出答案前用完了输出额度（常见于推理模型），可换用非推理模型或调低推理强度。'
    case 'forbidden_window': return '此操作只能在桌宠窗口中进行。'
    default: return '操作失败，请重试。'
  }
}

const empty: ModelSettingsInput = { endpoint: '', model: '', temperature: 0.3, timeoutSecs: 60, useSystemProxy: false, previewBeforeSend: true }

export function SettingsView() {
  const [saved, setSaved] = useState<ModelSettings>()
  const [form, setForm] = useState<ModelSettingsInput>(empty)
  const [key, setKey] = useState('')
  const [clearKey, setClearKey] = useState(false)
  const [busy, setBusy] = useState<'save' | 'test' | null>(null)
  const [notice, setNotice] = useState<{ tone: 'ok' | 'error'; text: string }>()
  const [loadError, setLoadError] = useState<string>()

  useEffect(() => {
    modelApi.get().then((value) => {
      setSaved(value)
      setForm({ endpoint: value.endpoint, model: value.model, temperature: value.temperature, timeoutSecs: value.timeoutSecs, useSystemProxy: value.useSystemProxy, previewBeforeSend: value.previewBeforeSend })
    }).catch((err: unknown) => setLoadError(modelErrorText(err)))
  }, [])

  const input = (): ModelSettingsInput => ({ ...form, apiKey: key.trim() || undefined, clearKey })
  const update = <K extends keyof ModelSettingsInput>(field: K, value: ModelSettingsInput[K]) => {
    setForm((previous) => ({ ...previous, [field]: value }))
    setNotice(undefined)
  }

  const save = async (event: FormEvent) => {
    event.preventDefault()
    setBusy('save')
    try {
      const next = await modelApi.save(input())
      setSaved(next)
      setKey('')
      setClearKey(false)
      setNotice({ tone: 'ok', text: '已保存。AI 点评会使用这个模型。' })
    } catch (err) {
      setNotice({ tone: 'error', text: modelErrorText(err) })
    } finally {
      setBusy(null)
    }
  }

  const test = async () => {
    setBusy('test')
    setNotice(undefined)
    try {
      const report: ConnectionReport = await modelApi.test(input())
      setNotice({ tone: 'ok', text: `连接成功：${report.model} 在 ${(report.latencyMs / 1000).toFixed(1)} 秒内回复「${report.reply}」。测试不会保存设置。` })
    } catch (err) {
      setNotice({ tone: 'error', text: modelErrorText(err) })
    } finally {
      setBusy(null)
    }
  }

  return (
    <main className="coach settings">
      <SeaAmbient />
      <form className="settings__body" onSubmit={(event) => { void save(event) }}>
        <header>
          <h1>模型设置</h1>
          <p>AI 点评、规则解释、技能整理和练习题使用这里配置的模型，与 ZCode 自身的模型无关。支持任何兼容 OpenAI <code>/chat/completions</code> 的服务。</p>
        </header>
        {loadError && <p className="coach-state coach-state--error" role="alert">{loadError}</p>}

        <fieldset>
          <legend>服务</legend>
          <label className="settings__field">
            <span>接口地址</span>
            <input type="url" required value={form.endpoint} placeholder="https://api.example.com/v1" autoComplete="off" spellCheck={false}
              onChange={(e) => update('endpoint', e.target.value)} />
            <small>填到 <code>/v1</code> 即可，也可以填完整的 <code>/chat/completions</code>。远程服务必须用 https；本机网关（如 http://127.0.0.1:8788/v1）可用 http。</small>
          </label>
          <label className="settings__field">
            <span>模型名称</span>
            <input required value={form.model} placeholder="例如 gpt-4o-mini、deepseek-chat" autoComplete="off" spellCheck={false}
              onChange={(e) => update('model', e.target.value)} />
          </label>
          <label className="settings__field">
            <span>API 密钥</span>
            <input type="password" value={key} autoComplete="off" spellCheck={false}
              placeholder={saved?.hasKey && !clearKey ? '已保存，留空则不修改' : '本机网关可以不填'}
              onChange={(e) => { setKey(e.target.value); setNotice(undefined) }} />
            <small>密钥用 Windows 账户加密保存在本机，界面不会再显示它，也不会写入日志。</small>
          </label>
          {saved?.hasKey && <label className="settings__check">
            <input type="checkbox" checked={clearKey} onChange={(e) => { setClearKey(e.target.checked); setNotice(undefined) }} />
            <span>删除已保存的密钥</span>
          </label>}
        </fieldset>

        <fieldset>
          <legend>调用</legend>
          <div className="settings__row">
            <label className="settings__field">
              <span>温度</span>
              <input type="number" min={0} max={2} step={0.1} value={form.temperature} onChange={(e) => update('temperature', Number(e.target.value))} />
            </label>
            <label className="settings__field">
              <span>超时（秒）</span>
              <input type="number" min={5} max={300} step={5} value={form.timeoutSecs} onChange={(e) => update('timeoutSecs', Number(e.target.value))} />
            </label>
          </div>
          <label className="settings__check">
            <input type="checkbox" checked={form.useSystemProxy} onChange={(e) => update('useSystemProxy', e.target.checked)} />
            <span>使用系统代理<small>访问远程服务需要代理时勾选；本机地址始终直连。</small></span>
          </label>
        </fieldset>

        <fieldset>
          <legend>隐私</legend>
          <label className="settings__check">
            <input type="checkbox" checked={form.previewBeforeSend} onChange={(e) => update('previewBeforeSend', e.target.checked)} />
            <span>发送前预览<small>每次调用模型前先显示将要发送的内容，可以删掉不想发的片段，确认后才发送。建议保持开启。</small></span>
          </label>
          <p className="settings__note">发送的内容只包含你的提示摘录（每轮最多 400 字，已隐藏密钥、邮箱和用户目录）和本地统计结论，不包含 AI 回复、文件内容或工具输出。</p>
        </fieldset>

        {notice && <p className={`settings__notice settings__notice--${notice.tone}`} role={notice.tone === 'error' ? 'alert' : 'status'}>{notice.text}</p>}
        <footer className="settings__actions">
          <button type="button" disabled={busy !== null || !form.endpoint || !form.model} onClick={() => { void test() }}>{busy === 'test' ? '正在测试…' : '测试连接'}</button>
          <button type="submit" className="settings__primary" disabled={busy !== null}>{busy === 'save' ? '正在保存…' : '保存'}</button>
        </footer>
      </form>
    </main>
  )
}
