import { useState } from 'react'
import type { FileEntry } from '../vite-env'
import { IconBoard, IconChevron, IconFile, IconFolder, IconFolderOpen, IconMore } from './icons'

interface FileTreeProps {
  entries: FileEntry[]
  activePath: string | null
  onOpenFile: (path: string) => void
  onCreateFile: (dirPath: string) => void
  onCreateFolder: (dirPath: string) => void
  onDelete: (entry: FileEntry) => void
  onRename: (entry: FileEntry) => void
  onReveal: (entry: FileEntry) => void
  revealLabel: string
  expandedPaths: Set<string>
  onToggleExpand: (path: string) => void
  expandAll?: boolean
}

export function FileTree(props: FileTreeProps) {
  return (
    <ul className="file-tree" role="tree" aria-label="文件目录">
      {props.entries.map((entry) => (
        <TreeNode key={entry.path} entry={entry} {...props} />
      ))}
    </ul>
  )
}

function TreeNode({
  entry,
  activePath,
  onOpenFile,
  onCreateFile,
  onCreateFolder,
  onDelete,
  onRename,
  onReveal,
  revealLabel,
  expandedPaths,
  onToggleExpand,
  expandAll = false,
}: FileTreeProps & { entry: FileEntry }) {
  const [menuOpen, setMenuOpen] = useState(false)
  const isActive = activePath === entry.path
  const expanded = expandAll || expandedPaths.has(entry.path)

  if (entry.isDirectory) {
    return (
      <li role="treeitem" aria-expanded={expanded} className="tree-node">
        <div
          className="tree-row folder-row"
          title={entry.name}
          onClick={() => onToggleExpand(entry.path)}
          onContextMenu={(e) => {
            e.preventDefault()
            setMenuOpen(true)
          }}
        >
          <span className="chevron">
            <IconChevron direction={expanded ? 'down' : 'right'} />
          </span>
          <span className="node-icon folder">
            {expanded ? <IconFolderOpen /> : <IconFolder />}
          </span>
          <span className="node-name">{entry.name}</span>
          <button
            type="button"
            className="node-more"
            title="更多"
            aria-expanded={menuOpen}
            onClick={(e) => {
              e.stopPropagation()
              setMenuOpen((v) => !v)
            }}
          >
            <IconMore />
          </button>
        </div>

        {menuOpen && (
          <ContextMenu
            onClose={() => setMenuOpen(false)}
            actions={[
              { label: '新建文件', onClick: () => onCreateFile(entry.path) },
              { label: '新建文件夹', onClick: () => onCreateFolder(entry.path) },
              { label: revealLabel, onClick: () => onReveal(entry) },
              { label: '重命名', onClick: () => onRename(entry) },
              { label: '删除', onClick: () => onDelete(entry), danger: true },
            ]}
          />
        )}

        {expanded && entry.children && entry.children.length > 0 && (
          <ul role="group">
            {entry.children.map((child) => (
              <TreeNode
                key={child.path}
                entry={child}
                entries={[]}
                activePath={activePath}
                onOpenFile={onOpenFile}
                onCreateFile={onCreateFile}
                onCreateFolder={onCreateFolder}
                onDelete={onDelete}
                onRename={onRename}
                onReveal={onReveal}
                revealLabel={revealLabel}
                expandedPaths={expandedPaths}
                onToggleExpand={onToggleExpand}
                expandAll={expandAll}
              />
            ))}
          </ul>
        )}
      </li>
    )
  }

  const extension = entry.name.match(/\.(?:board\.json|md)$/i)?.[0] ?? ''
  return (
    <li role="treeitem" aria-selected={isActive} className="tree-node">
      <div
        className={`tree-row${isActive ? ' active' : ''}`}
        title={entry.name}
        onClick={() => onOpenFile(entry.path)}
        onContextMenu={(e) => {
          e.preventDefault()
          setMenuOpen(true)
        }}
      >
        <span className="chevron spacer" />
        <span className="node-icon file">
          {extension.toLowerCase() === '.board.json' ? <IconBoard /> : <IconFile />}
        </span>
        <span className="node-name">
          {entry.name.slice(0, entry.name.length - extension.length)}
          <span className="node-extension">{extension}</span>
        </span>
        <button
          type="button"
          className="node-more"
          title="更多"
          aria-expanded={menuOpen}
          onClick={(e) => {
            e.stopPropagation()
            setMenuOpen((v) => !v)
          }}
        >
          <IconMore />
        </button>
      </div>

      {menuOpen && (
        <ContextMenu
          onClose={() => setMenuOpen(false)}
          actions={[
            ...(revealLabel
              ? [{ label: revealLabel, onClick: () => onReveal(entry) }]
              : []),
            { label: '重命名', onClick: () => onRename(entry) },
            { label: '删除', onClick: () => onDelete(entry), danger: true },
          ]}
        />
      )}
    </li>
  )
}

function ContextMenu({
  actions,
  onClose,
}: {
  actions: { label: string; onClick: () => void; danger?: boolean }[]
  onClose: () => void
}) {
  return (
    <>
      <div className="menu-backdrop" onClick={onClose} />
      <div className="context-menu">
        {actions.map((action) => (
          <button
            key={action.label}
            type="button"
            className={action.danger ? 'danger' : ''}
            onClick={() => {
              onClose()
              action.onClick()
            }}
          >
            {action.label}
          </button>
        ))}
      </div>
    </>
  )
}
