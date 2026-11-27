interface TauriInternals {
  invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>
}

const internals = (window as unknown as { __TAURI_INTERNALS__?: TauriInternals }).__TAURI_INTERNALS__
const token = (window as unknown as { __PLUGIN_TOKEN__?: string }).__PLUGIN_TOKEN__ ?? ''
export const pluginWindowId = (window as unknown as { __PLUGIN_WINDOW_ID__?: string }).__PLUGIN_WINDOW_ID__ ?? ''

/** The only host channel a plugin page has. */
export async function rpc<T>(method: string, params?: unknown): Promise<T> {
  if (!internals?.invoke) throw new Error('not_running')
  return internals.invoke('plugin_rpc', { token, method, params }) as Promise<T>
}

/** Host errors arrive as a JSON string; keep the documented code for UI mapping. */
export function errorCode(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error)
  try {
    const parsed = JSON.parse(text) as { code?: unknown }
    if (parsed && typeof parsed.code === 'string') return parsed.code
  } catch {
    // Plain string from an older host.
  }
  return text
}

export async function sidecar<T>(endpointId: string, params: unknown = {}): Promise<T> {
  for (let attempt = 0; ; attempt += 1) {
    try {
      return await rpc<T>('sidecar.call', { endpointId, params })
    } catch (error) {
      const code = errorCode(error)
      // A plugin window opens before its sidecar is ready, and the first paint
      // fires snapshot/insights/model.get together; the host may answer
      // not_running while starting or busy when the in-flight cap is full.
      // Retry both briefly so the first paint does not latch an error state.
      if ((code === 'not_running' || code === 'refused' || code === 'busy') && attempt < 6) {
        await new Promise((resolve) => setTimeout(resolve, 350))
        continue
      }
      // The host delivers error codes as strings, and the migrated views branch
      // on the bare code; wrapping them in Error would collapse every message.
      throw code
    }
  }
}
