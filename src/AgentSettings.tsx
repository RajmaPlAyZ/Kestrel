import { useState } from 'react'
import { open } from '@tauri-apps/plugin-dialog'
import { FolderOpen, Plus, X } from 'lucide-react'

export type Agent = { id: string; name: string; executable: string; args: string[] }
export type Model = { baseUrl: string; modelId: string; keyVariable: string }
type McpServer = { name: string; type: 'local'; command: string[] } | { name: string; type: 'remote'; url: string }
export type AgentPreferences = { agents: Agent[]; model: Model | null; servers: McpServer[] }
export type Launch = Pick<Agent, 'name' | 'executable' | 'args'> & {
  openCode?: Pick<AgentPreferences, 'model' | 'servers'>
}

export const presets: Agent[] = [
  { id: 'codex', name: 'Codex', executable: 'codex', args: [] },
  { id: 'opencode', name: 'OpenCode', executable: 'opencode', args: [] },
  { id: 'claude', name: 'Claude', executable: 'claude', args: [] },
  { id: 'antigravity-cli', name: 'Antigravity', executable: 'antigravity-cli', args: [] },
]

const storageKey = 'kestrel.agent-settings.v1'
const emptyAgent: Agent = { id: '', name: '', executable: '', args: [] }
const emptyModel: Model = { baseUrl: '', modelId: '', keyVariable: '' }
const lines = (value: string) => value.split(/\r?\n/).filter(line => line.trim() !== '')

export function loadAgentPreferences(): AgentPreferences {
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) ?? '{}') as Partial<AgentPreferences>
    return { agents: saved.agents ?? [], model: saved.model ?? null, servers: saved.servers ?? [] }
  } catch {
    return { agents: [], model: null, servers: [] }
  }
}

export function storeAgentPreferences(preferences: AgentPreferences) {
  localStorage.setItem(storageKey, JSON.stringify(preferences))
}

export function availableAgents(preferences: AgentPreferences) {
  const overrides = new Map(preferences.agents.map(agent => [agent.id, agent]))
  return [
    ...presets.map(preset => overrides.get(preset.id) ?? preset),
    ...preferences.agents.filter(agent => !presets.some(preset => preset.id === agent.id)),
  ]
}

export function AgentSettings({ preferences, tab, onSave, onClose }: {
  preferences: AgentPreferences
  tab: 'agents' | 'connections'
  onSave: (preferences: AgentPreferences) => void
  onClose: () => void
}) {
  const [page, setPage] = useState(tab)
  const [agent, setAgent] = useState<Agent>(emptyAgent)
  const [args, setArgs] = useState('')
  const [model, setModel] = useState(preferences.model ?? emptyModel)
  const [serverName, setServerName] = useState('')
  const [serverType, setServerType] = useState<'local' | 'remote'>('remote')
  const [serverTarget, setServerTarget] = useState('')
  const [error, setError] = useState('')

  function editAgent(record: Agent) {
    setAgent(record)
    setArgs(record.args.join('\n'))
    setError('')
  }

  async function browse() {
    try {
      const path = await open({ title: 'Choose Agent Executable', filters: [{ name: 'Programs and scripts', extensions: ['exe', 'com', 'cmd', 'bat', 'ps1'] }] })
      if (typeof path === 'string') setAgent(current => ({ ...current, executable: path }))
    } catch (problem) { setError(String(problem)) }
  }

  function saveAgent() {
    const name = agent.name.trim()
    const executable = agent.executable.trim()
    if (!name || !executable) return setError('Enter a name and executable.')
    const next = { id: agent.id || crypto.randomUUID(), name, executable, args: lines(args) }
    onSave({ ...preferences, agents: [...preferences.agents.filter(item => item.id !== next.id), next] })
    editAgent(next)
  }

  function saveModel() {
    const next = { baseUrl: model.baseUrl.trim(), modelId: model.modelId.trim(), keyVariable: model.keyVariable.trim() }
    if (!next.modelId || !validUrl(next.baseUrl)) return setError('Enter an HTTP or HTTPS base URL and a model ID.')
    if (next.keyVariable && !/^[a-z_][a-z0-9_]*$/i.test(next.keyVariable)) return setError('Enter the name of an environment variable for the API key.')
    onSave({ ...preferences, model: next })
    setError('')
  }

  function addServer() {
    const name = serverName.trim()
    if (!/^[a-z0-9_-]+$/i.test(name)) return setError('Use letters, numbers, hyphens, or underscores for the server name.')
    if (preferences.servers.some(server => server.name.toLowerCase() === name.toLowerCase())) return setError('That server name is already in use.')
    const target = serverTarget.trim()
    if (!target || (serverType === 'remote' && !validUrl(target))) return setError(serverType === 'remote' ? 'Enter a valid HTTP or HTTPS server URL.' : 'Enter the local executable on the first line.')
    const server: McpServer = serverType === 'local' ? { name, type: 'local', command: lines(target) } : { name, type: 'remote', url: target }
    onSave({ ...preferences, servers: [...preferences.servers, server] })
    setServerName('')
    setServerTarget('')
    setError('')
  }

  const savedAgent = preferences.agents.some(item => item.id === agent.id)
  const builtIn = presets.some(preset => preset.id === agent.id)

  return <div className="dialog-backdrop" onMouseDown={event => { if (event.target === event.currentTarget) onClose() }}>
    <section className="dialog agent-settings" role="dialog" aria-modal="true" aria-labelledby="settings-title">
      <header className="settings-header"><h2 id="settings-title">Agent settings</h2><button className="icon-button" aria-label="Close settings" onClick={onClose}><X size={17} /></button></header>
      <nav className="settings-tabs" aria-label="Agent settings">
        <button className={page === 'agents' ? 'active' : ''} onClick={() => { setPage('agents'); setError('') }}>Launchers</button>
        <button className={page === 'connections' ? 'active' : ''} onClick={() => { setPage('connections'); setError('') }}>OpenCode connections</button>
      </nav>
      <div className="settings-scroll">
        {page === 'agents' ? <div className="launcher-settings">
          <div className="saved-launchers">
            {availableAgents(preferences).map(item => <button key={item.id} className={'side-row' + (item.id === agent.id ? ' selected' : '')} onClick={() => editAgent(item)}>{item.name}</button>)}
            <button className={'side-row' + (!agent.id ? ' selected' : '')} onClick={() => editAgent(emptyAgent)}><Plus size={15} /> Add custom agent</button>
          </div>
          <form className="settings-form" onSubmit={event => { event.preventDefault(); saveAgent() }}>
            <label>Name<input value={agent.name} onChange={event => setAgent({ ...agent, name: event.target.value })} required /></label>
            <label>Executable <span className="input-row"><input placeholder="Command name or full path" value={agent.executable} onChange={event => setAgent({ ...agent, executable: event.target.value })} required /><button type="button" className="button" onClick={() => void browse()}><FolderOpen size={15} /> Browse</button></span></label>
            <label>Arguments <textarea rows={3} placeholder="One argument per line" value={args} onChange={event => setArgs(event.target.value)} /></label>
            <div className="dialog-actions">
              {savedAgent && <button type="button" className="button" onClick={() => {
                onSave({ ...preferences, agents: preferences.agents.filter(item => item.id !== agent.id) })
                editAgent(presets.find(item => item.id === agent.id) ?? emptyAgent)
              }}>{builtIn ? 'Reset to default' : 'Remove launcher'}</button>}
              <button className="button primary" type="submit">Save launcher</button>
            </div>
          </form>
        </div> : <div className="connection-settings">
          <form className="settings-form" onSubmit={event => { event.preventDefault(); saveModel() }}>
            <h3>Custom model</h3>
            <p>New OpenCode tabs use a Kestrel profile when a model or MCP server is configured.</p>
            <label>Base URL<input type="url" placeholder="http://localhost:11434/v1" value={model.baseUrl} onChange={event => setModel({ ...model, baseUrl: event.target.value })} required /></label>
            <div className="setting-columns">
              <label>Model ID<input value={model.modelId} onChange={event => setModel({ ...model, modelId: event.target.value })} required /></label>
              <label>API key variable <input placeholder="Optional" value={model.keyVariable} onChange={event => setModel({ ...model, keyVariable: event.target.value })} /></label>
            </div>
            <div className="dialog-actions">
              {preferences.model && <button className="button" type="button" onClick={() => { onSave({ ...preferences, model: null }); setModel(emptyModel) }}>Clear model</button>}
              <button className="button primary" type="submit">Save model</button>
            </div>
          </form>
          <form className="settings-form mcp-settings" onSubmit={event => { event.preventDefault(); addServer() }}>
            <h3>MCP servers</h3>
            {preferences.servers.map(server => <div className="mcp-row" key={server.name}>
              <span>{server.name} <small>{server.type}</small></span>
              <button className="icon-button" type="button" aria-label={'Remove ' + server.name} onClick={() => onSave({ ...preferences, servers: preferences.servers.filter(item => item.name !== server.name) })}><X size={15} /></button>
            </div>)}
            <div className="setting-columns">
              <label>Server name<input value={serverName} onChange={event => setServerName(event.target.value)} required /></label>
              <label>Transport<select value={serverType} onChange={event => { setServerType(event.target.value === 'local' ? 'local' : 'remote'); setServerTarget('') }}><option value="remote">Remote HTTP</option><option value="local">Local stdio</option></select></label>
            </div>
            {serverType === 'remote' ? <label>Server URL<input type="url" value={serverTarget} onChange={event => setServerTarget(event.target.value)} required /></label>
              : <label>Executable and arguments<textarea rows={3} placeholder="Executable on the first line, one argument per line after it" value={serverTarget} onChange={event => setServerTarget(event.target.value)} required /></label>}
            <div className="dialog-actions"><button className="button primary" type="submit">Add server</button></div>
          </form>
        </div>}
      </div>
      {error && <p role="alert" className="setting-error">{error}</p>}
    </section>
  </div>
}

function validUrl(value: string) {
  try {
    const url = new URL(value)
    return ['http:', 'https:'].includes(url.protocol) && Boolean(url.hostname) && !url.username && !url.password
  } catch { return false }
}
