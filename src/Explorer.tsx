import { ChevronDown, ChevronRight, File, FileCode2, FileJson, FileText, Folder, FolderOpen } from 'lucide-react'

export type Entry = { path: string; name: string; directory: boolean }

type Props = {
  root: string
  entries: Record<string, Entry[]>
  expanded: Set<string>
  selected: string | null
  onEntry: (entry: Entry) => void
  onContext: (entry: Entry, x: number, y: number) => void
}

export function FileIcon({ name }: { name: string }) {
  if (/\.(json|toml|ya?ml)$/i.test(name)) return <FileJson size={15} className="file-json" />
  if (/\.(ts|tsx|js|jsx|css|html|rs|py|go|c|cpp|java|sh|ps1)$/i.test(name)) return <FileCode2 size={15} className="file-code" />
  if (/\.(md|txt)$/i.test(name)) return <FileText size={15} className="file-text" />
  return <File size={15} />
}

export function Explorer(props: Props) {
  return <Tree {...props} parent={props.root} depth={0} />
}

function Tree({ parent, depth, ...props }: Props & { parent: string; depth: number }) {
  const entries = props.entries[parent]
  if (!entries) return <div className="tree-message" style={{ paddingLeft: 14 + depth * 15 }}>Loading…</div>
  if (!entries.length) return <div className="tree-message" style={{ paddingLeft: 14 + depth * 15 }}>Empty folder</div>
  return <ul className="tree-list">
    {entries.map(entry => {
      const isOpen = props.expanded.has(entry.path)
      return <li key={entry.path}>
        <button className={'tree-row' + (props.selected === entry.path ? ' selected' : '')}
          title={entry.name} style={{ paddingLeft: 10 + depth * 15 }}
          aria-expanded={entry.directory ? isOpen : undefined}
          onClick={() => props.onEntry(entry)}
          onContextMenu={event => { event.preventDefault(); props.onContext(entry, event.clientX, event.clientY) }}>
          <span className="tree-chevron">{entry.directory && (isOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />)}</span>
          {entry.directory
            ? isOpen ? <FolderOpen size={15} className="folder-icon" /> : <Folder size={15} className="folder-icon" />
            : <FileIcon name={entry.name} />}
          <span className="truncate">{entry.name}</span>
        </button>
        {entry.directory && isOpen && <Tree {...props} parent={entry.path} depth={depth + 1} />}
      </li>
    })}
  </ul>
}
