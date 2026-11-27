export const VISIBILITY_KEY = 'coach.sidebar.visibility.v1'

export type HiddenEntry = { id: string; label: string } & (
  { kind: 'project' } | { kind: 'conversation'; projectName: string; createdAt: number }
)

export function loadHiddenEntries(): HiddenEntry[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(VISIBILITY_KEY) ?? '[]')
    if (!Array.isArray(saved)) return []
    const entries: HiddenEntry[] = []
    const seen = new Set<string>()
    for (const entry of saved) {
      if (!entry || typeof entry.id !== 'string' || !entry.id || typeof entry.label !== 'string') continue
      const { kind, id, label, projectName, createdAt } = entry
      const key = `${kind}:${id}`
      if (seen.has(key)) continue
      if (kind === 'project') entries.push({ kind, id, label })
      else if (kind === 'conversation' && typeof projectName === 'string' && Number.isFinite(createdAt) && Math.abs(createdAt) <= 8.64e15) {
        entries.push({ kind, id, label, projectName, createdAt })
      } else continue
      seen.add(key)
    }
    return entries
  } catch {
    return []
  }
}

export function saveHiddenEntries(entries: HiddenEntry[]) {
  localStorage.setItem(VISIBILITY_KEY, JSON.stringify(entries))
}
