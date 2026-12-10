import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Layers3, SquareTerminal } from 'lucide-react'
import type { Launch } from './AgentSettings'

export type AgentTab = { sessionId: string; name: string }
type RuntimeTab = { tab_id: string; workspace_id: string; label: string; pane_count: number; focused: boolean; agent_status: string }
type RuntimeInventory = { tabs: RuntimeTab[]; workspaces: { workspace_id: string; label: string }[] }

export const registerAgent = (cwd: string, launch: Launch) => invoke<AgentTab>('create_agent_session', { cwd, launch })
export const removeAgent = (sessionId: string) => invoke<void>('remove_agent_session', { sessionId })
export const openRuntimeShell = (cwd: string) => invoke<void>('open_runtime_shell', { cwd })
export const runtimeAgents = [
  { id: 'codex', name: 'Codex' },
  { id: 'claude', name: 'Claude' },
  { id: 'opencode', name: 'OpenCode' },
  { id: 'agy', name: 'Antigravity' },
]

export function RuntimeSessions({ root, connected, open, toggle, onFocus }: {
  root: string | null
  connected: boolean
  open: boolean
  toggle: () => void
  onFocus: (tabId: string) => void
}) {
  const [inventory, setInventory] = useState<RuntimeInventory | null>(null)
  const [unavailable, setUnavailable] = useState(false)

  useEffect(() => {
    if (!root || !connected || !open) return
    let disposed = false
    let timer: number | undefined
    setInventory(null)
    setUnavailable(false)
    async function refresh() {
      try {
        const next = await invoke<RuntimeInventory>('runtime_inventory', { cwd: root })
        if (!disposed) {
          setInventory(next)
          setUnavailable(false)
        }
      } catch {
        if (!disposed) setUnavailable(true)
      } finally {
        if (!disposed) timer = window.setTimeout(refresh, 1800)
      }
    }
    void refresh()
    return () => { disposed = true; window.clearTimeout(timer) }
  }, [root, connected, open])

  if (!root) return null
  return <section className="sidebar-section runtime-sessions">
    <button className="section-toggle" aria-expanded={open} onClick={toggle}><Layers3 size={14} /><h2>Runtime sessions</h2></button>
    {open && <div className="runtime-session-list">
      {!connected || unavailable ? <div className="tree-message">Runtime is starting or disconnected.</div>
        : !inventory ? <div className="tree-message">Loading sessions…</div>
        : inventory.workspaces.map(group => <div key={group.workspace_id}>
          <div className="runtime-group-label truncate" title={group.label}>{group.label}</div>
          {inventory.tabs.filter(tab => tab.workspace_id === group.workspace_id).map(tab => <button
            className={'runtime-session' + (tab.focused ? ' selected' : '')} key={tab.tab_id} onClick={() => onFocus(tab.tab_id)}
            title={tab.label} aria-current={tab.focused ? 'true' : undefined}>
            <SquareTerminal size={14} /><span className="truncate">{tab.label}</span>
            <small>{tab.agent_status !== 'unknown' && tab.agent_status !== 'none' ? tab.agent_status : tab.pane_count + (tab.pane_count === 1 ? ' pane' : ' panes')}</small>
          </button>)}
        </div>)}
    </div>}
  </section>
}
