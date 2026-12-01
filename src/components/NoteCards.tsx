import { useState } from 'react'
import type { FileEntry } from '../vite-env'
import { IconBoard, IconFile } from './icons'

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

  return (
    <div className="note-board">
      {sections.map((section) => (
        <section key={section.key} className="note-section">
          <header className="note-section-title">
            <span>{section.title}</span>
            {section.folder && (
              <CardMenu
                label="文件夹操作"
                actions={[
                  { label: '新建文件', onClick: () => onCreateFile(section.folder!.path) },
                  { label: '新建文件夹', onClick: () => onCreateFolder(section.folder!.path) },
                  { label: revealLabel, onClick: () => onReveal(section.folder!) },
                  { label: '重命名', onClick: () => onRename(section.folder!) },
                  { label: '删除', onClick: () => onDelete(section.folder!), danger: true },
                ]}
              />
            )}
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
                    <CardMenu
                      label="笔记操作"
                      actions={[
                        ...(revealLabel
                          ? [{ label: revealLabel, onClick: () => onReveal(file) }]
                          : []),
                        { label: '重命名', onClick: () => onRename(file) },
                        { label: '删除', onClick: () => onDelete(file), danger: true },
                      ]}
                    />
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
  label,
  actions,
}: {
  label: string
  actions: { label: string; onClick: () => void; danger?: boolean }[]
}) {
  const [open, setOpen] = useState(false)
  return (
    <>
      <button
        type="button"
        className="note-card-more"
        title={label}
        aria-label={label}
        onClick={(event) => {
          event.stopPropagation()
          setOpen((value) => !value)
        }}
      >
        ···
      </button>
      {open && (
        <>
          <div className="menu-backdrop" onClick={() => setOpen(false)} />
          <div className="context-menu">
            {actions.map((action) => (
              <button
                key={action.label}
                type="button"
                className={action.danger ? 'danger' : ''}
                onClick={() => {
                  setOpen(false)
                  action.onClick()
                }}
              >
                {action.label}
              </button>
            ))}
          </div>
        </>
      )}
    </>
  )
}
