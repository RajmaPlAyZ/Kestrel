import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import Editor, { type OnMount } from '@monaco-editor/react'
import type { editor } from 'monaco-editor'
import {
  ChevronDown, ChevronRight, Code2, FilePlus2, FolderOpen,
  FolderPlus, GitBranch, Home, LayoutPanelLeft, PanelLeftClose, PanelLeftOpen, Plus,
  RefreshCw, Send, SquareTerminal, Terminal, Trash2, X,
} from 'lucide-react'
import logo from './assets/kestrel.png'
import { disposeModel, modelLanguage, modelPath } from './editor'
import { Explorer, FileIcon, type Entry } from './Explorer'
import { TerminalPane, type TerminalStatus } from './TerminalPane'
import { AgentSettings, availableAgents, loadAgentPreferences, storeAgentPreferences, type Agent, type AgentPreferences, type Launch } from './AgentSettings'
import { Dropdown, type MenuEntry } from './Dropdown'
import { CloneProject, chooseInstallers, type Installer } from './ProjectActions'

const modes = [
  { id: 'split', title: 'Split Workbench', label: 'Split', icon: LayoutPanelLeft },
  { id: 'agents', title: 'Agents', label: 'Agents', icon: SquareTerminal },
  { id: 'code', title: 'Code Editor', label: 'Code', icon: Code2 },
  { id: 'cli', title: 'CLI Terminal', label: 'CLI', icon: Terminal },
] as const
type Mode = typeof modes[number]['id'] | 'home'
type AgentTab = { sessionId: string; launch: Launch }
type Buffer = { path: string; name: string; initial: string; saved: string; dirty: boolean }
type Location = { path: string; line: number; column: number }
type Dialog =
  | { kind: 'file' | 'folder'; parent: string }
  | { kind: 'delete'; entry: Entry }
  | { kind: 'close'; path: string }
  | { kind: 'workspace'; path: string }

const statusLabels: Record<TerminalStatus, string> = {
  idle: 'Idle', starting: 'Starting', ready: 'Connected', stopped: 'Stopped', error: 'Needs attention',
}
const basename = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path
const dirname = (path: string) => path.replace(/[\\/][^\\/]+$/, '')
const childPath = (parent: string, name: string) => parent.replace(/[\\/]+$/, '') + '\\' + name
const recentKey = 'kestrel.recent-projects.v1'

function loadRecents(): string[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(recentKey) ?? '[]')
    return Array.isArray(value) ? value.filter((path): path is string => typeof path === 'string') : []
  } catch { return [] }
}

export function App() {
  const [root, setRoot] = useState<string | null>(null)
  const rootRef = useRef(root)
  rootRef.current = root
  const [mode, setMode] = useState<Mode>('home')
  const [sidebar, setSidebar] = useState(true)
  const [explorer, setExplorer] = useState(true)
  const [entries, setEntries] = useState<Record<string, Entry[]>>({})
  const [expanded, setExpanded] = useState(new Set<string>())
  const [selected, setSelected] = useState<Entry | null>(null)
  const [status, setStatus] = useState<Record<string, TerminalStatus>>({ agents: 'idle', cli: 'idle' })
  const [files, setFiles] = useState<Buffer[]>([])
  const [active, setActive] = useState<string | null>(null)
  const [cursor, setCursor] = useState({ line: 1, column: 1 })
  const [toast, setToast] = useState<{ text: string; error: boolean } | null>(null)
  const [dialog, setDialog] = useState<Dialog | null>(null)
  const [name, setName] = useState('')
  const [menu, setMenu] = useState<{ entry: Entry; x: number; y: number } | null>(null)
  const [recents, setRecents] = useState(loadRecents)
  const [dropdown, setDropdown] = useState<string | null>(null)
  const [showClone, setShowClone] = useState(false)
  const [cloning, setCloning] = useState(false)
  const [cleanup, setCleanup] = useState<Installer[]>([])
  const [deletingInstallers, setDeletingInstallers] = useState(false)
  const [showShortcuts, setShowShortcuts] = useState(false)
  const [preferences, setPreferences] = useState(loadAgentPreferences)
  const [settings, setSettings] = useState<'agents' | 'connections' | null>(null)
  const [agentTabs, setAgentTabs] = useState<AgentTab[]>([])
  const [activeAgent, setActiveAgent] = useState('agents')
  const [jump, setJump] = useState<Location | null>(null)
  const editorRef = useRef<editor.IStandaloneCodeEditor | null>(null)
  const filesRef = useRef(files)
  filesRef.current = files
  const saving = useRef(new Set<string>())
  const activeFile = files.find(file => file.path === active)
  const showAgents = Boolean(root && (mode === 'split' || mode === 'agents'))
  const showEditor = Boolean((root || activeFile) && (mode === 'split' || mode === 'code'))
  const showCli = Boolean(root && mode === 'cli')
  const showHome = mode === 'home' || (!root && !showEditor)
  const activeStatus = status[activeAgent] ?? 'idle'

  const report = (text: string, error = false) => setToast({ text, error })
  useEffect(() => {
    if (!toast) return
    const timeout = window.setTimeout(() => setToast(null), toast.error ? 8000 : 3500)
    return () => window.clearTimeout(timeout)
  }, [toast])

  const onStatus = useCallback((kind: string, next: TerminalStatus) => {
    setStatus(current => ({ ...current, [kind]: next }))
  }, [])

  async function loadDirectory(path: string, workspace = rootRef.current) {
    try {
      const children = await invoke<Entry[]>('list_dir_tree', { root: path })
      if (rootRef.current === workspace) setEntries(current => ({ ...current, [path]: children }))
    } catch (error) {
      if (rootRef.current === workspace) {
        setEntries(current => ({ ...current, [path]: [] }))
        report(String(error), true)
      }
    }
  }

  function discard(path: string) {
    const remaining = filesRef.current.filter(file => file.path !== path)
    setFiles(remaining)
    setActive(current => current === path ? remaining.at(-1)?.path ?? null : current)
    // Let Monaco switch away from the old model before disposing it.
    requestAnimationFrame(() => disposeModel(path))
  }

  async function changeWorkspace(path: string) {
    try {
      const next = await invoke<string>('open_workspace', { root: path })
      if (next === rootRef.current) return
      const previous = filesRef.current.map(file => file.path)
      rootRef.current = next
      setRoot(next)
      setFiles([])
      setActive(null)
      setJump(null)
      setEntries({})
      setSelected(null)
      setExpanded(new Set())
      setStatus({ agents: 'starting', cli: 'starting' })
      setAgentTabs([])
      setActiveAgent('agents')
      const nextRecents = [next, ...recents.filter(path => path.toLowerCase() !== next.toLowerCase())].slice(0, 12)
      setRecents(nextRecents)
      localStorage.setItem(recentKey, JSON.stringify(nextRecents))
      setMode('split')
      requestAnimationFrame(() => previous.forEach(disposeModel))
      await loadDirectory(next, next)
    } catch (error) { report(String(error), true) }
  }

  async function pickWorkspace() {
    try {
      const path = await open({ directory: true, multiple: false, title: 'Open Project Folder', defaultPath: root ?? undefined })
      if (typeof path === 'string') openRecent(path)
    } catch (error) { report(String(error), true) }
  }

  function openRecent(path: string) {
    if (path.toLowerCase() === rootRef.current?.toLowerCase()) {
      setMode('split')
    } else if (filesRef.current.some(file => file.dirty)) {
      setDialog({ kind: 'workspace', path })
    } else {
      void changeWorkspace(path)
    }
  }

  async function pickPreviousVersions() {
    try { setCleanup(await chooseInstallers()) }
    catch (error) { report(String(error), true) }
  }

  async function deletePreviousVersions() {
    if (deletingInstallers) return
    setDeletingInstallers(true)
    const failed: Installer[] = []
    let problem = ''
    for (const installer of cleanup) {
      try { await invoke('delete_installer', { path: installer.path }) }
      catch (error) {
        failed.push(installer)
        problem ||= String(error)
      }
    }
    const removed = cleanup.length - failed.length
    setCleanup(failed)
    setDeletingInstallers(false)
    if (problem) report(problem, true)
    else report(removed === 1 ? 'Deleted 1 installer' : 'Deleted ' + removed + ' installers')
  }

  async function openFile(path: string, location?: Location, label = basename(path)) {
    const workspace = rootRef.current
    try {
      if (!filesRef.current.some(file => file.path === path)) {
        const content = await invoke<string>('read_file', { path })
        if (workspace !== rootRef.current) return
        setFiles(current => current.some(file => file.path === path) ? current : [
          ...current, { path, name: label, initial: content, saved: content, dirty: false },
        ])
      }
      setActive(path)
      setMode(current => current === 'split' && workspace ? current : 'code')
      if (location) setJump(location)
    } catch (error) { report(String(error), true) }
  }

  async function openConfig() {
    try {
      const path = await invoke<string>('agent_config_path')
      await openFile(path, undefined, 'Agent Config')
    } catch (error) { report(String(error), true) }
  }

  async function openTerminalFile(path: string, line: number, column = 1) {
    if (!root) return
    try {
      const resolved = await invoke<string>('resolve_file_link', { path, cwd: root })
      if (rootRef.current !== root) return
      await openFile(resolved, { path: resolved, line, column })
    } catch (error) { report(String(error), true) }
  }

  function selectEntry(entry: Entry) {
    setSelected(entry)
    if (!entry.directory) {
      void openFile(entry.path)
      return
    }
    const next = new Set(expanded)
    if (next.has(entry.path)) next.delete(entry.path)
    else {
      next.add(entry.path)
      if (!entries[entry.path]) void loadDirectory(entry.path)
    }
    setExpanded(next)
  }

  function requestCreate(kind: 'file' | 'folder', entry = selected) {
    if (!root) return
    setName('')
    const parent = entry ? entry.directory ? entry.path : dirname(entry.path) : root
    setDialog({ kind, parent: parent.length < root.length ? root : parent })
  }

  async function confirmDialog() {
    if (!dialog) return
    const action = dialog
    if (action.kind === 'file' || action.kind === 'folder') {
      const trimmed = name.trim()
      if (!trimmed || /[<>:"/\\|?*\u0000-\u001f]/.test(trimmed) || trimmed.endsWith('.')) {
        report('Enter a valid Windows file or folder name.', true)
        return
      }
      try {
        const path = childPath(action.parent, trimmed)
        await invoke(action.kind === 'file' ? 'create_file' : 'create_dir', { path })
        setDialog(null)
        setExpanded(current => new Set([...current, action.parent]))
        await loadDirectory(action.parent)
        if (action.kind === 'file') await openFile(path)
      } catch (error) { report(String(error), true) }
      return
    }
    setDialog(null)
    if (action.kind === 'close') discard(action.path)
    else if (action.kind === 'workspace') await changeWorkspace(action.path)
    else if (action.kind === 'delete') {
      try {
        await invoke('delete_path', { path: action.entry.path })
        const deleted = (path: string) => path === action.entry.path || path.startsWith(action.entry.path + '\\')
        const removed = filesRef.current.filter(file => deleted(file.path))
        const remaining = filesRef.current.filter(file => !deleted(file.path))
        setFiles(remaining)
        setActive(current => current && deleted(current) ? remaining.at(-1)?.path ?? null : current)
        requestAnimationFrame(() => removed.forEach(file => disposeModel(file.path)))
        if (selected?.path === action.entry.path) setSelected(null)
        setEntries(current => Object.fromEntries(Object.entries(current).filter(([path]) => !deleted(path))))
        setExpanded(current => new Set([...current].filter(path => !deleted(path))))
        const parent = dirname(action.entry.path)
        if (root) await loadDirectory(parent.length < root.length ? root : parent)
      } catch (error) { report(String(error), true) }
    }
  }

  async function saveFile() {
    const file = activeFile
    const model = editorRef.current?.getModel()
    if (!file || !model || model.uri.toString() !== modelPath(file.path) || saving.current.has(file.path)) return
    const content = model.getValue(undefined, true)
    saving.current.add(file.path)
    try {
      await invoke('write_file', { path: file.path, content })
      setFiles(current => current.map(candidate => candidate.path === file.path
        ? { ...candidate, saved: content, dirty: !model.isDisposed() && model.getValue(undefined, true) !== content }
        : candidate))
      report('Saved ' + file.name)
    } catch (error) { report(String(error), true) }
    finally { saving.current.delete(file.path) }
  }

  async function sendSelection() {
    const instance = editorRef.current
    const selection = instance?.getSelection()
    const model = instance?.getModel()
    if (!root || activeStatus !== 'ready') return report('Open an agent terminal first.', true)
    if (!activeFile || !model || !selection || selection.isEmpty()) return report('Select some code in the editor first.', true)
    try {
      await invoke('send_selection_to_agent', {
        sessionId: activeAgent,
        filePath: activeFile.path,
        startLine: selection.startLineNumber,
        endLine: selection.endColumn === 1 && selection.endLineNumber > selection.startLineNumber
          ? selection.endLineNumber - 1 : selection.endLineNumber,
        text: model.getValueInRange(selection),
      })
      if (mode === 'code') setMode('split')
      report('Selection sent to Agents')
    } catch (error) { report(String(error), true) }
  }

  function launch(agent: Agent) {
    if (!root) return
    const sessionId = 'agent-' + crypto.randomUUID()
    const request: Launch = { name: agent.name, executable: agent.executable, args: agent.args }
    if (agent.id === 'opencode') request.openCode = { model: preferences.model, servers: preferences.servers }
    setAgentTabs(current => [...current, { sessionId, launch: request }])
    setActiveAgent(sessionId)
    setMode(current => current === 'split' ? current : 'agents')
  }

  async function launchShell() {
    if (!root) return
    setActiveAgent('agents')
    setMode(current => current === 'split' ? current : 'agents')
    try {
      await invoke('run_agent_tab', { target: 'shell', cwd: root })
    } catch (error) { report(String(error), true) }
  }

  function closeAgent(sessionId: string) {
    setAgentTabs(current => current.filter(tab => tab.sessionId !== sessionId))
    if (activeAgent === sessionId) setActiveAgent('agents')
  }

  function savePreferences(next: AgentPreferences) {
    setPreferences(next)
    storeAgentPreferences(next)
  }

  function onEditorChange(content: string | undefined) {
    const model = editorRef.current?.getModel()
    if (content === undefined || !activeFile || !model || model.uri.toString() !== modelPath(activeFile.path)) return
    const dirty = model.getValue(undefined, true) !== activeFile.saved
    if (dirty !== activeFile.dirty) setFiles(current => current.map(file => file.path === active ? { ...file, dirty } : file))
  }

  const onEditorMount: OnMount = instance => {
    editorRef.current = instance
    instance.onDidChangeCursorPosition(({ position }) => setCursor({ line: position.lineNumber, column: position.column }))
    instance.onDidChangeModel(() => {
      const position = instance.getPosition()
      if (position) setCursor({ line: position.lineNumber, column: position.column })
    })
    if (jump) moveToLine(instance, jump)
    setJump(null)
  }

  function moveToLine(instance: editor.IStandaloneCodeEditor, location: Location) {
    const model = instance.getModel()
    if (!model || model.uri.toString() !== modelPath(location.path)) return
    const position = model.validatePosition({ lineNumber: location.line, column: location.column })
    instance.setPosition(position)
    instance.revealPositionInCenter(position)
    instance.focus()
  }

  useEffect(() => {
    if (!jump || !showEditor || !activeFile || activeFile.path !== jump.path) return
    const frame = requestAnimationFrame(() => {
      if (!editorRef.current) return
      moveToLine(editorRef.current, jump)
      setJump(null)
    })
    return () => cancelAnimationFrame(frame)
  }, [jump, showEditor, activeFile])

  useEffect(() => {
    const shortcuts = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        if (event.target instanceof Element && event.target.closest('[role="menu"]')) return
        setDropdown(null)
        setMenu(null)
        setDialog(null)
        setSettings(null)
        setShowShortcuts(false)
        if (!cloning) setShowClone(false)
        if (!deletingInstallers) setCleanup([])
        return
      }
      if (settings || dialog || showClone || cleanup.length || showShortcuts) return
      if (!event.ctrlKey || event.metaKey || event.shiftKey) return
      const key = event.key.toLowerCase()
      const nextMode = Number(key) >= 1 && Number(key) <= 4 ? modes[Number(key) - 1] : undefined
      if (event.altKey && key === 'h') {
        event.preventDefault()
        event.stopPropagation()
        void sendSelection()
      } else if (!event.altKey && (key === 'b' || key === 's' || nextMode)) {
        event.preventDefault()
        event.stopPropagation()
        if (key === 'b') setSidebar(current => !current)
        else if (key === 's' && showEditor) void saveFile()
        else if (nextMode) setMode(nextMode.id)
      }
    }
    window.addEventListener('keydown', shortcuts, true)
    return () => window.removeEventListener('keydown', shortcuts, true)
  })

  useEffect(() => {
    const beforeUnload = (event: BeforeUnloadEvent) => {
      if (!filesRef.current.some(file => file.dirty)) return
      event.preventDefault()
      event.returnValue = ''
    }
    window.addEventListener('beforeunload', beforeUnload)
    return () => window.removeEventListener('beforeunload', beforeUnload)
  }, [])

  function closeFile(path: string) {
    if (files.find(file => file.path === path)?.dirty) setDialog({ kind: 'close', path })
    else discard(path)
  }

  const focusFirst = (event: ReactKeyboardEvent) => {
    if (event.key === 'Escape') setDialog(null)
  }

  async function edit(command: string) {
    const instance = editorRef.current
    if (!instance || !activeFile || !showEditor) return
    instance.focus()
    try {
      if (command === 'undo' || command === 'redo') instance.trigger('menu', command, null)
      else await instance.getAction(command)?.run()
    } catch (error) { report(String(error), true) }
  }

  const launchOptions: MenuEntry[][] = [
    [...availableAgents(preferences).map(agent => ({ label: agent.name, select: () => launch(agent) })),
      { label: 'Agent shell', disabled: status.agents !== 'ready', select: () => void launchShell() }],
    [{ label: 'Configure launchers…', select: () => setSettings('agents') }],
  ]
  const menus: { label: string; groups: MenuEntry[][] }[] = [
    { label: 'File', groups: [
      [{ label: 'Open project…', select: () => void pickWorkspace() },
        { label: 'Git clone…', select: () => setShowClone(true) },
        { label: 'Delete previous versions…', select: () => void pickPreviousVersions() }],
      recents.slice(0, 5).map(path => ({ label: 'Open recent: ' + basename(path), select: () => openRecent(path) })),
      [{ label: 'New file…', disabled: !root || showHome, select: () => requestCreate('file') },
        { label: 'Save file', detail: 'Ctrl+S', disabled: !activeFile || !showEditor, select: () => void saveFile() },
        { label: 'Close file', disabled: !activeFile || !showEditor, select: () => { if (activeFile) closeFile(activeFile.path) } }],
    ] },
    { label: 'Edit', groups: [
      [['Undo', 'Ctrl+Z', 'undo'], ['Redo', 'Ctrl+Y', 'redo']],
      [['Cut', 'Ctrl+X', 'editor.action.clipboardCutAction'], ['Copy', 'Ctrl+C', 'editor.action.clipboardCopyAction'], ['Paste', 'Ctrl+V', 'editor.action.clipboardPasteAction']],
      [['Find', 'Ctrl+F', 'actions.find'], ['Select all', 'Ctrl+A', 'editor.action.selectAll']],
    ].map(group => group.map(([label, detail, command]) => ({ label, detail, disabled: !activeFile || !showEditor, select: () => void edit(command) }))) },
    { label: 'View', groups: [
      [{ label: 'Home', select: () => setMode('home') },
        { label: sidebar ? 'Hide sidebar' : 'Show sidebar', detail: 'Ctrl+B', disabled: showHome, select: () => setSidebar(!sidebar) }],
      modes.map(({ id, title }, index) => ({ label: title, detail: 'Ctrl+' + (index + 1), disabled: !root && (id !== 'code' || !activeFile), select: () => setMode(id) })),
      [{ label: 'Agent settings…', select: () => setSettings('connections') },
        { label: 'Edit runtime config', select: () => void openConfig() }],
    ] },
    { label: 'Help', groups: [[
      { label: 'Keyboard shortcuts', select: () => setShowShortcuts(true) },
      { label: 'Kestrel on GitHub', select: () => void invoke('open_web_link', { url: 'https://github.com/RajmaPlAyZ/Kestrel' }).catch(error => report(String(error), true)) },
    ]] },
  ]

  return <div className="desktop-frame" onClick={event => {
    if (menu) setMenu(null)
    if (dropdown && event.target instanceof Element && !event.target.closest('[data-dropdown]')) setDropdown(null)
  }}>
    <header className="desktop-menu">
      <img className="desktop-icon" src={logo} alt="" />
      <nav aria-label="Application menu">
        {menus.map(({ label, groups }) => <Dropdown key={label} label={label} groups={groups}
          expanded={dropdown === label} change={open => setDropdown(open ? label : null)}>{label}</Dropdown>)}
      </nav>
    </header>
    <div className="app-shell">
    <aside className="sidebar" aria-label="Workbench sidebar" hidden={!sidebar || showHome}>
      <div className="brand">
        <button className="side-row" onClick={() => setMode('home')}><Home size={16} /> Home</button>
        <button className="icon-button brand-toggle" title="Hide sidebar (Ctrl+B)" aria-label="Hide sidebar" onClick={() => setSidebar(false)}><PanelLeftClose size={17} /></button>
      </div>
      <section className="sidebar-section explorer-section">
        <div className="explorer-header">
          <button className="section-toggle" onClick={() => setExplorer(current => !current)} aria-expanded={explorer}>
            {explorer ? <ChevronDown size={14} /> : <ChevronRight size={14} />}<h2>{root ? basename(root) : 'Explorer'}</h2>
          </button>
          <div className="tree-tools">
            <button className="icon-button" title="New file" aria-label="New file" disabled={!root} onClick={() => requestCreate('file')}><FilePlus2 size={14} /></button>
            <button className="icon-button" title="New folder" aria-label="New folder" disabled={!root} onClick={() => requestCreate('folder')}><FolderPlus size={14} /></button>
            <button className="icon-button" title="Refresh explorer" aria-label="Refresh explorer" disabled={!root} onClick={() => {
              if (root) for (const dir of [root, ...expanded]) void loadDirectory(dir)
            }}><RefreshCw size={13} /></button>
          </div>
        </div>
        {explorer && <div className="explorer-scroll">
          {root ? <Explorer root={root} entries={entries} expanded={expanded} selected={selected?.path ?? null} onEntry={selectEntry}
            onContext={(entry, x, y) => { setSelected(entry); setMenu({ entry, x, y }) }} />
            : <p className="tree-message">No folder open</p>}
        </div>}
      </section>
      <section className="sidebar-section actions-section">
        <button className="side-row" title="Send selection (Ctrl+Alt+H)" onClick={() => void sendSelection()} disabled={!activeFile || activeStatus !== 'ready'}><Send size={15} /><span>Send selection</span></button>
      </section>
    </aside>
    <main className="workbench">
      <header className="workbench-header" hidden={showHome}>
        {!sidebar && <button className="icon-button show-sidebar" title="Show sidebar (Ctrl+B)" aria-label="Show sidebar" onClick={() => setSidebar(true)}><PanelLeftOpen size={19} /></button>}
        <nav className="mode-tabs" aria-label="View">
          {modes.map(({ id, label, icon: Icon }, index) => <button key={id} className={'mode-tab' + (id === mode ? ' active' : '')}
            title={label + ' (Ctrl+' + (index + 1) + ')'} aria-current={id === mode ? 'page' : undefined} onClick={() => setMode(id)}>
            <Icon size={15} />{label}
          </button>)}
        </nav>
        {root && mode !== 'home' && <span className="header-project truncate" title={root}>{basename(root)}</span>}
      </header>
      {files.length > 0 && mode !== 'home' && <div className="file-tabs" aria-label="Open files">
        {files.map(file => <div key={file.path} className={'file-tab' + (file.path === active && showEditor ? ' active' : '')}>
          <button className="file-select" title={file.name} onClick={() => void openFile(file.path)}><FileIcon name={file.name} /><span>{file.name}</span>{file.dirty && <span className="dirty-dot" title="Unsaved changes" />}</button>
          <button className="icon-button file-close" title={'Close ' + file.name} aria-label={'Close ' + file.name} onClick={() => closeFile(file.path)}><X size={13} /></button>
        </div>)}
      </div>}
      <div className={'canvas ' + (mode === 'split' && root ? 'split-layout' : '')}>
        {showHome && <nav className="home-actions" aria-label="Project actions">
          <button className="home-action home-action-primary" onClick={() => void pickWorkspace()}><FolderOpen size={20} /> Open project</button>
          <button className="home-action" onClick={() => setShowClone(true)}><GitBranch size={20} /> Git clone</button>
          <button className="home-action" onClick={() => void pickPreviousVersions()}><Trash2 size={19} /> Delete previous versions</button>
        </nav>}
        <section className="pane agents-pane" hidden={!showAgents}>
          <div className="agent-tab-bar">
            <div className="agent-tabs" aria-label="Agent terminals">
              <button className={'agent-tab' + (activeAgent === 'agents' ? ' active' : '')} aria-pressed={activeAgent === 'agents'} onClick={() => setActiveAgent('agents')}><SquareTerminal size={15} /> Runtime</button>
              {agentTabs.map(({ sessionId, launch }) => <div className={'agent-tab-group' + (sessionId === activeAgent ? ' active' : '')} key={sessionId}>
                <button className="agent-tab" aria-pressed={sessionId === activeAgent} onClick={() => setActiveAgent(sessionId)}>{launch.name}</button>
                <button className="icon-button agent-tab-close" aria-label={'Close ' + launch.name + ' tab'} onClick={() => closeAgent(sessionId)}><X size={13} /></button>
              </div>)}
            </div>
            <Dropdown label="Quick launch" className="launch-dropdown" groups={launchOptions}
              expanded={dropdown === 'launch'} change={open => setDropdown(open ? 'launch' : null)}><Plus size={17} /></Dropdown>
            <div className="pane-state" title={statusLabels[activeStatus]}><span className={'status-dot ' + activeStatus} /><span>{statusLabels[activeStatus]}</span></div>
          </div>
          <div className="terminal-view" hidden={activeAgent !== 'agents'}>
            <TerminalPane kind="agents" cwd={root} visible={showAgents && activeAgent === 'agents'} onStatus={onStatus} onFile={(...args) => void openTerminalFile(...args)} />
          </div>
          {agentTabs.map(({ sessionId, launch }) => <div className="terminal-view" hidden={activeAgent !== sessionId} key={sessionId}>
            <TerminalPane kind="agent" sessionId={sessionId} launch={launch} cwd={root} visible={showAgents && activeAgent === sessionId} onStatus={onStatus} onFile={(...args) => void openTerminalFile(...args)} />
          </div>)}
        </section>
        <section className="pane editor-pane" hidden={!showEditor}>
          <div className="pane-header"><Code2 size={16} /><strong>Code Editor</strong>{activeFile && <span>{activeFile.name}</span>}</div>
          {!activeFile && <div className="editor-empty"><Code2 size={30} /><p>Open a file from the Project Explorer.</p></div>}
          <div className="editor-host" hidden={!activeFile}>
            {(root || activeFile) && <Editor theme="kestrel" path={activeFile ? modelPath(activeFile.path) : undefined}
              defaultValue={activeFile?.initial ?? ''} language={activeFile ? modelLanguage(activeFile.path) : 'plaintext'}
              onMount={onEditorMount} onChange={onEditorChange} options={{
                automaticLayout: true, fontFamily: '"Cascadia Code", Consolas, monospace', fontSize: 14,
                minimap: { enabled: false }, scrollBeyondLastLine: false, renderLineHighlight: 'line',
                scrollbar: { verticalScrollbarSize: 9, horizontalScrollbarSize: 9, useShadows: false },
                padding: { top: 12, bottom: 12 }, fixedOverflowWidgets: true,
              }} />}
          </div>
          <div className="editor-status">{activeFile && <><span>Ln {cursor.line}, Col {cursor.column}</span><span>UTF-8</span><span>{modelLanguage(activeFile.path)}</span></>}</div>
        </section>
        <section className="pane cli-pane" hidden={!showCli}>
          <PaneHeader icon={Terminal} title="CLI Terminal" status={status.cli} detail="PowerShell" />
          <TerminalPane kind="cli" cwd={root} visible={showCli} onStatus={onStatus} onFile={(...args) => void openTerminalFile(...args)} />
        </section>
      </div>
    </main>
    </div>
    {toast && <div className={'toast' + (toast.error ? ' error' : '')} role={toast.error ? 'alert' : 'status'}>
      {toast.text}<button className="icon-button" aria-label="Dismiss notification" onClick={() => setToast(null)}><X size={15} /></button>
    </div>}
    {menu && <div className="context-menu" style={{ left: Math.min(menu.x, window.innerWidth - 163), top: Math.min(menu.y, window.innerHeight - 125) }}>
      <button onClick={() => requestCreate('file', menu.entry)}><FilePlus2 size={15} /> New File</button>
      <button onClick={() => requestCreate('folder', menu.entry)}><FolderPlus size={15} /> New Folder</button>
      <button onClick={() => setDialog({ kind: 'delete', entry: menu.entry })}><Trash2 size={15} /> Delete</button>
    </div>}
    {dialog && <div className="dialog-backdrop" onKeyDown={focusFirst}>
      <form className="dialog" role="dialog" aria-modal="true" aria-labelledby="dialog-title" onSubmit={event => { event.preventDefault(); void confirmDialog() }}>
        <h2 id="dialog-title">{dialog.kind === 'file' ? 'New File' : dialog.kind === 'folder' ? 'New Folder' : dialog.kind === 'delete' ? 'Delete ' + dialog.entry.name : 'Discard unsaved changes?'}</h2>
        {(dialog.kind === 'file' || dialog.kind === 'folder')
          ? <label>Name <input autoFocus value={name} onChange={event => setName(event.target.value)} /></label>
          : <p>{dialog.kind === 'delete'
              ? dialog.entry.directory ? 'This permanently removes the selected folder and its contents.' : 'This permanently removes the selected file.'
              : 'Any unsaved edits will be lost.'}</p>}
        <div className="dialog-actions">
          <button autoFocus={dialog.kind !== 'file' && dialog.kind !== 'folder'} type="button" className="button" onClick={() => setDialog(null)}>Cancel</button>
          <button className="button primary" type="submit">{dialog.kind === 'file' || dialog.kind === 'folder' ? 'Create' : dialog.kind === 'delete' ? 'Delete' : 'Discard'}</button>
        </div>
      </form>
    </div>}
    {settings && <AgentSettings preferences={preferences} tab={settings} onSave={savePreferences} onClose={() => setSettings(null)} />}
    {showClone && <CloneProject close={() => setShowClone(false)} onBusy={setCloning} done={path => { setShowClone(false); openRecent(path) }} />}
    {cleanup.length > 0 && <div className="dialog-backdrop">
      <section className="dialog project-dialog" role="dialog" aria-modal="true" aria-labelledby="cleanup-title">
        <h2 id="cleanup-title">Delete previous versions?</h2>
        <p>These installer files will be permanently deleted. Installed apps and project files stay in place.</p>
        <ul className="installer-list">{cleanup.map(item => <li key={item.path} title={item.path}>{item.name}</li>)}</ul>
        <div className="dialog-actions">
          <button autoFocus className="button" disabled={deletingInstallers} onClick={() => setCleanup([])}>Cancel</button>
          <button className="button danger" disabled={deletingInstallers} onClick={() => void deletePreviousVersions()}>{deletingInstallers ? 'Deleting…' : 'Delete installers'}</button>
        </div>
      </section>
    </div>}
    {showShortcuts && <div className="dialog-backdrop">
      <section className="dialog project-dialog" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title">
        <h2 id="shortcuts-title">Keyboard shortcuts</h2>
        <dl className="shortcut-list">
          {modes.map(({ id, title }, index) => <div key={id}><dt>{title}</dt><dd><kbd>Ctrl+{index + 1}</kbd></dd></div>)}
          <div><dt>Toggle sidebar</dt><dd><kbd>Ctrl+B</kbd></dd></div>
          <div><dt>Save file</dt><dd><kbd>Ctrl+S</kbd></dd></div>
          <div><dt>Send selection to agent</dt><dd><kbd>Ctrl+Alt+H</kbd></dd></div>
        </dl>
        <div className="dialog-actions"><button autoFocus className="button" onClick={() => setShowShortcuts(false)}>Close</button></div>
      </section>
    </div>}
  </div>
}

function PaneHeader({ icon: Icon, title, status, detail }: {
  icon: typeof Terminal; title: string; status: TerminalStatus; detail: string
}) {
  return <div className="pane-header">
    <Icon size={16} /><strong>{title}</strong><span>{detail}</span>
    <div className="pane-state"><span className={'status-dot ' + status} /> {statusLabels[status]}</div>
  </div>
}
