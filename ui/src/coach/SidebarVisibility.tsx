import { useEffect, useLayoutEffect, useRef, type KeyboardEvent } from 'react'
import { dateTime, Icon } from './shared'
import type { HiddenEntry } from './hiddenEntries'

export type SidebarMenuTarget = {
  entry: HiddenEntry
  trigger: HTMLButtonElement
  x: number
  y: number
  keyboard: boolean
}

export function SidebarContextMenu({ target, onHide, onDismiss }: {
  target: SidebarMenuTarget
  onHide: () => void
  onDismiss: (returnFocus: boolean) => void
}) {
  const menu = useRef<HTMLDivElement>(null)
  const action = useRef<HTMLButtonElement>(null)

  useLayoutEffect(() => {
    const node = menu.current
    if (!node) return
    const margin = 8
    node.style.left = `${Math.max(margin, Math.min(target.x, window.innerWidth - node.offsetWidth - margin))}px`
    node.style.top = `${Math.max(margin, Math.min(target.y, window.innerHeight - node.offsetHeight - margin))}px`
    ;(target.keyboard ? action.current : node)?.focus({ preventScroll: true })
  }, [target])

  useEffect(() => {
    const outside = (event: Event) => {
      if (!(event.target instanceof Node) || !menu.current?.contains(event.target)) onDismiss(false)
    }
    const close = () => onDismiss(true)
    document.addEventListener('pointerdown', outside)
    document.addEventListener('contextmenu', outside, true)
    window.addEventListener('blur', close)
    window.addEventListener('resize', close)
    window.addEventListener('scroll', close, true)
    return () => {
      document.removeEventListener('pointerdown', outside)
      document.removeEventListener('contextmenu', outside, true)
      window.removeEventListener('blur', close)
      window.removeEventListener('resize', close)
      window.removeEventListener('scroll', close, true)
    }
  }, [onDismiss])

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Tab') {
      onDismiss(true)
    } else if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      onDismiss(true)
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault()
      action.current?.focus()
    }
  }

  return <div ref={menu} className="coach-context-menu" role="menu" aria-label={target.entry.label} tabIndex={-1}
    onKeyDown={onKeyDown} onContextMenu={(event) => event.preventDefault()}>
    <button ref={action} type="button" role="menuitem" tabIndex={-1} onClick={onHide}>
      <Icon name="eyeOff" />{target.entry.kind === 'project' ? '隐藏项目分组' : '隐藏会话'}
    </button>
  </div>
}

export function HiddenSidebarDialog({ entries, error, onRestore, onDismiss }: {
  entries: HiddenEntry[]
  error?: string
  onRestore: (entry: HiddenEntry) => boolean
  onDismiss: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const closeButton = useRef<HTMLButtonElement>(null)
  const restoreFocus = useRef<number | undefined>(undefined)

  useLayoutEffect(() => {
    const node = dialog.current
    if (!node || node.open) return
    if (typeof node.showModal === 'function') node.showModal()
    else node.setAttribute('open', '')
    closeButton.current?.focus()
  }, [])

  useLayoutEffect(() => {
    if (restoreFocus.current === undefined) return
    const buttons = dialog.current?.querySelectorAll<HTMLButtonElement>('.coach-restore')
    const button = buttons?.[Math.min(restoreFocus.current, buttons.length - 1)] ?? closeButton.current
    button?.focus()
    restoreFocus.current = undefined
  }, [entries])

  const close = () => {
    const node = dialog.current
    if (typeof node?.close === 'function') node.close()
    else node?.removeAttribute('open')
    onDismiss()
  }

  return <dialog ref={dialog} className="coach-preview coach-hidden-dialog" aria-labelledby="coach-hidden-title"
    onCancel={(event) => { event.preventDefault(); close() }}>
    <header>
      <h2 id="coach-hidden-title">已隐藏</h2>
      <button ref={closeButton} className="coach-hidden-close" type="button" aria-label="关闭已隐藏" onClick={close}><Icon name="x" /></button>
    </header>
    {entries.length ? <ul>
      {entries.map((entry, index) => <li key={`${entry.kind}:${entry.id}`}>
        <div>
          <strong>{entry.label}</strong>
          <span>{entry.kind === 'project' ? '项目分组' : `${entry.projectName} · ${dateTime.format(entry.createdAt)}`}</span>
        </div>
        <button className="coach-restore" type="button" aria-label={`恢复${entry.kind === 'project' ? '项目分组' : '会话'}：${entry.label}`}
          onClick={() => { if (onRestore(entry)) restoreFocus.current = index }}><Icon name="refresh" />恢复</button>
      </li>)}
    </ul> : <p className="coach-hidden-empty">没有隐藏的项目或会话。</p>}
    {error && <p className="coach-hidden-error" role="alert">{error}</p>}
  </dialog>
}
