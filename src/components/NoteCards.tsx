import { useLayoutEffect, useRef, useState } from 'react'
import type { FileEntry } from '../vite-env'
import {
  IconBoard,
  IconClose,
  IconFile,
  IconFolder,
  IconMore,
  IconNewFile,
  IconNewFolder,
  IconRename,
  IconTrash,
} from './icons'

interface NoteCardsProps {
  entries: FileEntry[]
  activePath: string | null
  onOpenFile: (path: string) => void
  onCreateFile: (dirPath: string) => void
  onCreateFolder: (dirPath: string) => void
  onDelete: (entry: FileEntry) => void
  onRename: (entry: FileEntry) => void
  onReveal: (entry: FileEntry) => void
  revealLabel: string
}

interface Section {
  key: string
  title: string
  folder: FileEntry | null
  files: FileEntry[]
  vacant: boolean
}

function collect(entries: FileEntry[], prefix: string, sections: Section[]) {
  const files = entries.filter((entry) => !entry.isDirectory)
  if (files.length > 0) {
    sections.push({
      key: `files:${prefix || '/'}`,
      title: prefix || '笔记',
      folder: null,
      files,
      vacant: false,
    })
  }
  for (const dir of entries.filter((entry) => entry.isDirectory)) {
    const title = prefix ? `${prefix} / ${dir.name}` : dir.name
    const children = dir.children ?? []
    sections.push({
      key: dir.path,
      title,
      folder: dir,
      files: children.filter((entry) => !entry.isDirectory),
      vacant: children.length === 0,
    })
    collect(
      children.filter((entry) => entry.isDirectory),
      title,
      sections,
    )
  }
}

function displayName(name: string) {
  return name.replace(/\.board\.json$/i, '').replace(/\.md$/i, '')
}

export function NoteCards({
  entries,
  activePath,
  onOpenFile,
  onCreateFile,
  onCreateFolder,
  onDelete,
  onRename,
  onReveal,
  revealLabel,
}: NoteCardsProps) {
  const sections: Section[] = []
  collect(entries, '', sections)
  if (sections.length === 0) {
    return <p className="note-empty">这个文件夹里还没有笔记。</p>
  }

  function renderMenu(entry: FileEntry) {
    return (
      <CardMenu
        entry={entry}
        actions={[
          ...(entry.isDirectory
            ? [
                { label: '新建文件', Icon: IconNewFile, onClick: () => onCreateFile(entry.path) },
                { label: '新建文件夹', Icon: IconNewFolder, onClick: () => onCreateFolder(entry.path) },
              ]
            : []),
          ...(revealLabel
            ? [{ label: revealLabel, Icon: IconFolder, onClick: () => onReveal(entry) }]
            : []),
          { label: '重命名', Icon: IconRename, onClick: () => onRename(entry) },
          { label: '删除', Icon: IconTrash, onClick: () => onDelete(entry), danger: true },
        ]}
      />
    )
  }

  return (
    <div className="note-board">
      {sections.map((section) => (
        <section key={section.key} className="note-section">
          <header className="note-section-title">
            <span>{section.title}</span>
            {section.folder && renderMenu(section.folder)}
          </header>
          {section.vacant ? (
            <p className="note-empty">空文件夹</p>
          ) : section.files.length === 0 ? null : (
            <div className="note-grid">
              {section.files.map((file) => {
                const board = file.name.toLowerCase().endsWith('.board.json')
                return (
                  <article
                    key={file.path}
                    className={`note-card${activePath === file.path ? ' active' : ''}`}
                  >
                    <button
                      type="button"
                      className="note-card-open"
                      onClick={() => onOpenFile(file.path)}
                    >
                      <span className="note-card-icon" aria-hidden="true">
                        {board ? <IconBoard /> : <IconFile />}
                      </span>
                      <span className="note-card-name">{displayName(file.name)}</span>
                      <span className="note-card-kind">{board ? '白板' : '笔记'}</span>
                    </button>
                    {renderMenu(file)}
                  </article>
                )
              })}
            </div>
          )}
        </section>
      ))}
    </div>
  )
}

function CardMenu({
  entry,
  actions,
}: {
  entry: FileEntry
  actions: { label: string; Icon: typeof IconFile; onClick: () => void; danger?: boolean }[]
}) {
  const [open, setOpen] = useState(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const label = entry.isDirectory ? '文件夹操作' : '笔记操作'
  useLayoutEffect(() => {
    if (open) dialog.current?.showModal()
  }, [open])

  return (
    <>
      <button
        type="button"
        className="note-card-more"
        title={label}
        aria-label={`${label}：${entry.name}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(true)}
      >
        <IconMore />
      </button>
      {open && (
        <dialog
          ref={dialog}
          className="note-actions"
          aria-label={`${label}：${entry.name}`}
          onClose={() => setOpen(false)}
          onClick={(event) => {
            if (event.target === event.currentTarget) event.currentTarget.close()
          }}
        >
          <div className="note-actions-body">
            <div className="note-actions-header">
              <span>{entry.name}</span>
              <button type="button" aria-label="关闭" onClick={() => dialog.current?.close()}>
                <IconClose />
              </button>
            </div>
            {actions.map(({ label, Icon, danger, onClick }) => (
              <button
                key={label}
                type="button"
                className={danger ? 'danger' : ''}
                onClick={() => {
                  dialog.current?.close()
                  onClick()
                }}
              >
                <Icon />
                {label}
              </button>
            ))}
          </div>
        </dialog>
      )}
    </>
  )
}
