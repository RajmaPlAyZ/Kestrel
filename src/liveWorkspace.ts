import { useEffect, useRef } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

export type FileSnapshot = { kind: 'text'; content: string } | { kind: 'missing' }
export type SaveResult = { kind: 'saved' } | { kind: 'conflict'; disk: FileSnapshot }
export type FileChange = { path: string; kind: 'changed' | 'removed' | 'directory' }
export type ChangeBatch = { root: string; changes: FileChange[]; rescan: boolean }

export function useLiveWorkspace(root: string | null, onBatch: (batch: ChangeBatch) => void) {
  const callback = useRef(onBatch)
  callback.current = onBatch

  useEffect(() => {
    if (!root) return
    let canceled = false
    let unlisten: UnlistenFn | undefined
    let polling: number | undefined

    const connect = async () => {
      unlisten = await listen<ChangeBatch>('workspace-changes', ({ payload }) => {
        if (!canceled && payload.root.toLowerCase() === root.toLowerCase()) callback.current(payload)
      })
      if (canceled) {
        unlisten()
        return
      }
      await invoke('watch_workspace_changes', { cwd: root })
    }

    void connect().catch(() => {
      // Some redirected or network drives cannot provide native notifications.
      if (!canceled) polling = window.setInterval(() => {
        callback.current({ root, changes: [], rescan: true })
      }, 1500)
    })
    return () => {
      canceled = true
      unlisten?.()
      window.clearInterval(polling)
    }
  }, [root])
}
