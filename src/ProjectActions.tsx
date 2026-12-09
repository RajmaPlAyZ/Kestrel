import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { FolderOpen } from 'lucide-react'

export type Installer = { name: string; path: string }

function repoFolder(url: string) {
  try {
    return new URL(url).pathname.split('/').filter(Boolean).at(-1)?.replace(/\.git$/i, '') ?? ''
  } catch {
    return ''
  }
}

export function CloneProject({ close, done, onBusy }: {
  close: () => void
  done: (path: string) => void
  onBusy: (busy: boolean) => void
}) {
  const [url, setUrl] = useState('')
  const [parent, setParent] = useState('')
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState('')

  async function chooseParent() {
    try {
      const path = await open({ directory: true, multiple: false, title: 'Choose Clone Destination', defaultPath: parent || undefined })
      if (typeof path === 'string') setParent(path)
    } catch (error) { setFailure(String(error)) }
  }

  async function clone() {
    if (busy) return
    setBusy(true)
    onBusy(true)
    setFailure('')
    try {
      const path = await invoke<string>('clone_project', { url, parent, name: name || repoFolder(url) })
      done(path)
    } catch (error) {
      setFailure(String(error))
    } finally {
      onBusy(false)
      setBusy(false)
    }
  }

  return <div className="dialog-backdrop">
    <form className="dialog project-dialog" role="dialog" aria-modal="true" aria-labelledby="clone-title"
      onSubmit={event => { event.preventDefault(); void clone() }}>
      <h2 id="clone-title">Git clone</h2>
      <label>Repository URL<input autoFocus type="url" required value={url} disabled={busy} placeholder="https://github.com/owner/repository.git"
        onChange={event => setUrl(event.target.value)} /></label>
      <label>Destination
        <span className="input-row">
          <input value={parent} readOnly placeholder="Choose a parent folder" />
          <button type="button" className="button" disabled={busy} onClick={() => void chooseParent()}><FolderOpen size={15} /> Browse</button>
        </span>
      </label>
      <label>Folder name<input value={name} placeholder={repoFolder(url) || 'Repository name'} disabled={busy} onChange={event => setName(event.target.value)} /></label>
      {failure && <p className="project-dialog-error" role="alert">{failure}</p>}
      <div className="dialog-actions">
        <button type="button" className="button" disabled={busy} onClick={close}>Cancel</button>
        <button type="submit" className="button primary" disabled={busy || !parent || !url.trim() || !(name.trim() || repoFolder(url))}>{busy ? 'Cloning…' : 'Clone project'}</button>
      </div>
    </form>
  </div>
}

export async function chooseInstallers(): Promise<Installer[]> {
  const paths = await open({
    multiple: true,
    title: 'Select Previous Kestrel Installers',
    filters: [{ name: 'Kestrel installers', extensions: ['exe'] }],
  })
  if (!paths) return []
  return invoke('inspect_installers', { paths: Array.isArray(paths) ? paths : [paths] })
}
