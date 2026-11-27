// Transport shim: the coach views were written against the host IPC module, so
// this file keeps that API and routes every call through the plugin sidecar.

import { rpc, sidecar } from '@/tauri'
import type {
  AiResult,
  AiTask,
  CoachDays,
  CoachInsights,
  CoachSnapshot,
  ConnectionReport,
  ModelSettings,
  ModelSettingsInput,
  Preview,
  Template,
  TemplateInput,
} from '@/coach/types'

interface JobStatus {
  jobId: string
  stage: 'queued' | 'requesting' | 'done' | 'failed' | 'cancelled'
  elapsedMs: number
  error: string | null
  hasResult: boolean
}

const POLL_MS = 500

async function waitForJob(jobId: string): Promise<AiResult> {
  for (;;) {
    const status = await sidecar<JobStatus>('job.status', { jobId })
    if (status.stage === 'done') return sidecar<AiResult>('job.result', { jobId })
    if (status.stage === 'failed') throw new Error(status.error ?? 'bad_response')
    if (status.stage === 'cancelled') throw new Error('cancelled')
    await new Promise((resolve) => setTimeout(resolve, POLL_MS))
  }
}

export function getCoachSnapshot(
  days: CoachDays,
  project: string | null,
  conversation: string | null,
): Promise<CoachSnapshot> {
  return sidecar<CoachSnapshot>('snapshot', { days, project, conversation })
}

export const coachApi = {
  insights: (days: CoachDays, project: string | null, conversation: string | null) =>
    sidecar<CoachInsights>('insights', { days, project, conversation }),
  prepare: (task: AiTask) => sidecar<Preview>('ai.prepare', task),
  send: async (id: string, keep: string[]) => {
    const { jobId } = await sidecar<{ jobId: string }>('ai.send', { previewId: id, keep })
    return waitForJob(jobId)
  },
  discard: (id: string) => sidecar<void>('ai.discard', { id }),
  templates: () =>
    sidecar<{ templates: Template[] }>('templates.list').then((result) => result.templates),
  saveTemplate: (template: TemplateInput) =>
    sidecar<{ template: Template }>('templates.save', template).then((result) => result.template),
  deleteTemplate: (id: string) => sidecar<void>('templates.delete', { id }),
  // The usage counter endpoint was removed with the migration subsystem; the
  // list still renders, the count simply stays at its stored value.
  useTemplate: async (_id: string) => undefined,
  exportTemplates: () =>
    sidecar<{ markdown: string }>('templates.export').then((result) => result.markdown),
  importTemplates: (markdown: string) =>
    sidecar<{ added: number }>('templates.import', { content: markdown }).then(
      (result) => result.added,
    ),
  openSettings: () => rpc<void>('window.open', { windowId: 'model' }),
}

export const modelApi = {
  get: () => sidecar<ModelSettings>('model.get', {}),
  save: (settings: ModelSettingsInput) => sidecar<ModelSettings>('model.save', settings),
  test: (settings: ModelSettingsInput) => sidecar<ConnectionReport>('model.test', settings),
}
