import { useId, useLayoutEffect, useRef, type ReactNode } from 'react'

export type MenuEntry = {
  label: string
  detail?: string
  disabled?: boolean
  select: () => void
}

export function Dropdown({ label, children, groups, expanded, change, className }: {
  label: string
  children: ReactNode
  groups: MenuEntry[][]
  expanded: boolean
  change: (open: boolean) => void
  className?: string
}) {
  const id = useId()
  const wrapper = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const panel = useRef<HTMLDivElement>(null)

  useLayoutEffect(() => {
    if (!expanded) return
    const position = () => {
      const anchor = trigger.current?.getBoundingClientRect()
      const menu = panel.current
      if (!anchor || !menu) return
      menu.style.left = Math.max(8, Math.min(anchor.left, window.innerWidth - menu.offsetWidth - 8)) + 'px'
      menu.style.top = (anchor.bottom + 5) + 'px'
      menu.style.maxHeight = Math.max(60, window.innerHeight - anchor.bottom - 14) + 'px'
    }
    position()
    window.addEventListener('resize', position)
    return () => window.removeEventListener('resize', position)
  }, [expanded])

  function focusItem(index: number) {
    wrapper.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')[index]?.focus()
  }

  return <div className={'dropdown ' + (className ?? '')} data-dropdown ref={wrapper}>
    <button ref={trigger} type="button" className="dropdown-trigger" aria-label={label}
      title={label} aria-haspopup="menu" aria-expanded={expanded} aria-controls={expanded ? id : undefined}
      onClick={() => change(!expanded)}
      onKeyDown={event => {
        if (event.key !== 'ArrowDown') return
        event.preventDefault()
        change(true)
        requestAnimationFrame(() => focusItem(0))
      }}>{children}</button>
    {expanded && <div ref={panel} className="dropdown-panel" id={id} role="menu" aria-label={label}
      onKeyDown={event => {
        if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          change(false)
          trigger.current?.focus()
          return
        }
        if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return
        event.preventDefault()
        const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')]
        if (!buttons.length) return
        const current = buttons.indexOf(document.activeElement as HTMLButtonElement)
        const step = event.key === 'ArrowUp' ? -1 : 1
        const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1
          : (Math.max(current, 0) + step + buttons.length) % buttons.length
        buttons[next].focus()
      }}>
      {groups.filter(group => group.length).map((group, index) => <div className="dropdown-group" role="group" key={index}>
        {group.map((entry, item) => <button key={item} type="button" role="menuitem" disabled={entry.disabled}
          title={entry.label} onClick={() => { change(false); entry.select() }}>
          <span className="truncate">{entry.label}</span>{entry.detail && <kbd>{entry.detail}</kbd>}
        </button>)}
      </div>)}
    </div>}
  </div>
}
