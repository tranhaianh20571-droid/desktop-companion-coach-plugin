// Smoke test for the sidecar HTTP contract.
// Usage: node scripts/smoke-sidecar.mjs [path-to-exe]
import { spawn } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const exe = process.argv[2] ?? 'target/debug/coach-sidecar.exe'
const port = 59888
const token = 'smoke-token'
const root = mkdtempSync(join(tmpdir(), 'coach-smoke-'))
const dataDir = join(root, 'data')
const logFile = join(root, 'sidecar.log')

const child = spawn(exe, ['--port', String(port), '--data-dir', dataDir, '--log-file', logFile], {
  stdio: ['pipe', 'pipe', 'pipe'],
})
let stderr = ''
child.stderr.on('data', (chunk) => {
  stderr += chunk.toString()
})
child.stdin.write(`${token}\n`)

const url = (path) => `http://127.0.0.1:${port}${path}`
const headers = { 'X-Token': token, 'Content-Type': 'application/json' }

async function waitReady() {
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const response = await fetch(url('/health'), { headers })
      if (response.ok) return
    } catch {
      // not listening yet
    }
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
  throw new Error(`health never became ready; stderr=${stderr}`)
}

try {
  await waitReady()
  const health = await fetch(url('/health'), { headers })
  console.log('health', health.status, await health.text())

  const denied = await fetch(url('/health'))
  console.log('unauth', denied.status)

  const list = await fetch(url('/api/templates/list'), { method: 'POST', headers, body: '{}' })
  console.log('list', list.status, await list.text())

  const save = await fetch(url('/api/templates/save'), {
    method: 'POST',
    headers,
    body: JSON.stringify({ title: '冒烟', body: '正文', tags: [], source: 'smoke' }),
  })
  console.log('save', save.status, await save.text())

  const settings = await fetch(url('/api/settings/set'), {
    method: 'POST',
    headers,
    body: JSON.stringify({ hiddenEntries: [], quizHistory: [], prefs: {} }),
  })
  console.log('settings', settings.status, await settings.text())

  const model = await fetch(url('/api/model/get'), { method: 'POST', headers, body: '{}' })
  console.log('model', model.status, (await model.text()).slice(0, 160))

  const snapshot = await fetch(url('/api/snapshot'), {
    method: 'POST',
    headers,
    body: JSON.stringify({ days: 7 }),
  })
  const snapshotText = await snapshot.text()
  console.log('snapshot', snapshot.status, 'bytes', snapshotText.length)

  const insights = await fetch(url('/api/insights'), {
    method: 'POST',
    headers,
    body: JSON.stringify({ days: 7 }),
  })
  const insightsText = await insights.text()
  console.log('insights', insights.status, 'bytes', insightsText.length)

  const prepare = await fetch(url('/api/ai/prepare'), {
    method: 'POST',
    headers,
    body: JSON.stringify({ kind: 'rewrite', text: '整理一下这句话' }),
  })
  console.log('prepare-without-model', prepare.status, (await prepare.text()).slice(0, 120))
} finally {
  child.stdin.write('shutdown\n')
  const exited = await Promise.race([
    new Promise((resolve) => child.once('exit', () => resolve(true))),
    new Promise((resolve) => setTimeout(() => resolve(false), 1000)),
  ])
  if (!exited) child.kill()
  console.log('exited', exited)
  console.log('root', root)
}
