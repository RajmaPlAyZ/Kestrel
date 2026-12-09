import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import { WebLinksAddon } from '@xterm/addon-web-links'
import { WebglAddon } from '@xterm/addon-webgl'
import type { Launch } from './AgentSettings'

export type TerminalKind = 'agents' | 'cli' | 'agent'
export type TerminalStatus = 'idle' | 'starting' | 'ready' | 'stopped' | 'error'

type Props = {
  kind: TerminalKind
  sessionId?: string
  launch?: Launch
  cwd: string | null
  visible: boolean
  onStatus: (sessionId: string, status: TerminalStatus) => void
  onFile: (path: string, line: number, column?: number) => void
}

type Output = { generation: number; bytes: number[] }
type Connection = { generation?: number; queue: Output[]; exits: Set<number> }

const theme = {
  background: '#151619', foreground: '#d8dfed', cursor: '#bfc3ff',
  selectionBackground: '#343569', black: '#0b0e14', brightBlack: '#53617c',
  blue: '#818cf8', brightBlue: '#a5b4fc', green: '#5ee5af', cyan: '#79d8df',
  red: '#f28a9a', yellow: '#f4c787', magenta: '#c3a3f5', white: '#d8dfed',
}

// The final numeric component identifies a line, with an optional column.
const fileLinks = /(?:"([^"\r\n]+)"|([A-Za-z]:[\\/][^:"'<>()[\]│\r\n]+|(?:\.{1,2}[\\/]|[\\/])?[^\s:"'<>()[\]│]+)):(\d+)(?::(\d+))?/g

function parseFileLink(value: string) {
  const match = Array.from(value.matchAll(fileLinks)).find(result => result[0] === value)
  if (!match) return null
  const path = match[1] ?? match[2]
  if (!/[\\/._a-z]/i.test(path) || !Number(match[3])) return null
  return { path, line: Number(match[3]), column: match[4] ? Number(match[4]) : undefined }
}

export function TerminalPane({ kind, sessionId = kind, launch, cwd, visible, onStatus, onFile }: Props) {
  const host = useRef<HTMLDivElement>(null)
  const terminal = useRef<Terminal>(null)
  const fit = useRef<FitAddon>(null)
  const serial = useRef(Promise.resolve())
  const connection = useRef<Connection | null>(null)
  const fileRequest = useRef(onFile)
  fileRequest.current = onFile
  const [retry, setRetry] = useState(0)
  const [problem, setProblem] = useState('')

  useEffect(() => {
    if (!host.current) return
    const xterm = new Terminal({
      theme, cols: 80, rows: 24, fontSize: 13, lineHeight: 1.16,
      fontFamily: '"Cascadia Code", Consolas, monospace',
      cursorBlink: true, scrollback: 7000, allowProposedApi: true,
      linkHandler: {
        activate: (_event, uri) => {
          if (uri.startsWith('file:')) {
            try {
              const url = new URL(uri)
              const suffix = url.hash.match(/^#L?(\d+)(?::(\d+))?$/i)
              const path = decodeURIComponent(url.pathname).replace(/^\/(?=[A-Za-z]:)/, '')
              const location = parseFileLink(path)
              if (suffix) fileRequest.current(path, Number(suffix[1]), suffix[2] ? Number(suffix[2]) : undefined)
              else if (location) fileRequest.current(location.path, location.line, location.column)
              else fileRequest.current(path, 1)
            } catch { /* Ignore malformed terminal links. */ }
          } else if (/^https?:\/\//i.test(uri)) {
            void invoke('open_web_link', { url: uri }).catch(() => undefined)
          }
        },
      },
    })
    const fitAddon = new FitAddon()
    terminal.current = xterm
    fit.current = fitAddon
    xterm.loadAddon(fitAddon)
    xterm.loadAddon(new WebLinksAddon((_event, url) => {
      void invoke('open_web_link', { url }).catch(() => undefined)
    }))
    xterm.open(host.current)
    try {
      const webgl = new WebglAddon()
      webgl.onContextLoss(() => webgl.dispose())
      xterm.loadAddon(webgl)
    } catch { /* The built-in DOM renderer remains available. */ }

    const links = xterm.registerLinkProvider({
      provideLinks(lineNumber, callback) {
        const bufferLine = xterm.buffer.active.getLine(lineNumber - 1)
        const line = bufferLine?.translateToString(true) ?? ''
        if (!bufferLine) return callback(undefined)
        const columnAt = (offset: number) => {
          let index = 0
          for (let col = 0; col < bufferLine.length; col += 1) {
            const cell = bufferLine.getCell(col)
            if (!cell || cell.getWidth() === 0) continue
            if (index >= offset) return col + 1
            index += cell.getChars().length || 1
          }
          return bufferLine.length + 1
        }
        callback(Array.from(line.matchAll(fileLinks)).flatMap(match => {
          const location = parseFileLink(match[0])
          if (!location) return []
          return [{
            text: match[0],
            range: {
              start: { x: columnAt(match.index), y: lineNumber },
              end: { x: columnAt(match.index + match[0].length) - 1, y: lineNumber },
            },
            activate: () => fileRequest.current(location.path, location.line, location.column),
          }]
        }))
      },
    })
    const input = xterm.onData(data => {
      if (connection.current?.generation !== undefined) {
        void invoke('write_pty_session', { sessionId, data }).catch(() => undefined)
      }
    })
    const resize = xterm.onResize(({ cols, rows }) => {
      if (connection.current?.generation !== undefined) {
        void invoke('resize_pty_session', { sessionId, cols, rows }).catch(() => undefined)
      }
    })
    const observer = new ResizeObserver(() => {
      if (host.current?.clientWidth && host.current.clientHeight) fitAddon.fit()
    })
    observer.observe(host.current)
    return () => {
      observer.disconnect()
      links.dispose()
      input.dispose()
      resize.dispose()
      xterm.dispose()
      terminal.current = null
      fit.current = null
    }
  }, [sessionId])

  useEffect(() => {
    if (!cwd) return
    const xterm = terminal.current
    if (!xterm) return
    const current: Connection = { queue: [], exits: new Set() }
    connection.current = current
    let canceled = false
    const unlisten: UnlistenFn[] = []
    const start = async () => {
      if (canceled) return
      setProblem('')
      onStatus(sessionId, 'starting')
      xterm.reset()
      xterm.clear()
      const output = await listen<Output>('pty-output-' + sessionId, ({ payload }) => {
        if (canceled) return
        if (current.generation === undefined) current.queue.push(payload)
        else if (payload.generation === current.generation) xterm.write(Uint8Array.from(payload.bytes))
      })
      unlisten.push(output)
      if (canceled) return output()
      const exit = await listen<number>('pty-exit-' + sessionId, ({ payload }) => {
        if (canceled) return
        if (current.generation === undefined) current.exits.add(payload)
        else if (payload === current.generation) {
          current.generation = undefined
          onStatus(sessionId, 'stopped')
          setProblem('Terminal session ended.')
        }
      })
      unlisten.push(exit)
      if (canceled) return exit()
      const generation = await invoke<number>('spawn_pty_session', {
        sessionId, kind, launch, cwd, cols: xterm.cols, rows: xterm.rows,
      })
      if (canceled) return
      for (const payload of current.queue) {
        if (payload.generation === generation) xterm.write(Uint8Array.from(payload.bytes))
      }
      current.queue.length = 0
      if (current.exits.has(generation)) {
        onStatus(sessionId, 'stopped')
        setProblem('Terminal session ended.')
        return
      }
      current.generation = generation
      onStatus(sessionId, 'ready')
      if (host.current?.clientWidth) fit.current?.fit()
      void invoke('resize_pty_session', { sessionId, cols: xterm.cols, rows: xterm.rows }).catch(() => undefined)
    }
    serial.current = serial.current.then(start).catch((error: unknown) => {
      if (canceled) return
      onStatus(sessionId, 'error')
      setProblem(String(error))
    })
    return () => {
      canceled = true
      connection.current = null
      unlisten.forEach(dispose => dispose())
      serial.current = serial.current.then(() => invoke<void>('close_pty_session', { sessionId })).catch(() => undefined)
    }
  }, [cwd, kind, launch, onStatus, retry, sessionId])

  useEffect(() => {
    if (!visible) return
    const frame = requestAnimationFrame(() => {
      if (host.current?.clientWidth) fit.current?.fit()
    })
    return () => cancelAnimationFrame(frame)
  }, [visible])

  return <div className="terminal-body">
    <div ref={host} className="terminal-host" aria-label={launch ? launch.name + ' terminal' : kind === 'cli' ? 'PowerShell terminal' : 'Agents terminal'} />
    {problem && <div className="terminal-problem" role="status">
      <span>{problem}</span><button className="button" onClick={() => setRetry(retry + 1)}>Restart terminal</button>
    </div>}
  </div>
}
