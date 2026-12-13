const iconProps = {
  className: 'ui-icon',
  width: 16,
  height: 16,
  viewBox: '0 0 16 16',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 1.25,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  'aria-hidden': true,
}

export function IconSidebar() {
  return (
    <svg {...iconProps}>
      <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
      <path d="M5.75 2.5v11" />
    </svg>
  )
}

export function IconFolder() {
  return (
    <svg {...iconProps}>
      <path d="M1.5 4A1.5 1.5 0 0 1 3 2.5h3l2 2h5A1.5 1.5 0 0 1 14.5 6v6a1.5 1.5 0 0 1-1.5 1.5H3A1.5 1.5 0 0 1 1.5 12Z" />
    </svg>
  )
}

export function IconFolderOpen() {
  return (
    <svg {...iconProps}>
      <path d="M1.5 12V4A1.5 1.5 0 0 1 3 2.5h3l2 2h4a1.5 1.5 0 0 1 1.5 1.5v1" />
      <path d="M1.5 12 3 7.8A1.25 1.25 0 0 1 4.2 7H14a.9.9 0 0 1 .85 1.2l-1.55 4.3a1.5 1.5 0 0 1-1.4 1H2.6A1.15 1.15 0 0 1 1.5 12Z" />
    </svg>
  )
}

export function IconPlus() {
  return (
    <svg {...iconProps}>
      <path d="M8 2.5v11M2.5 8h11" />
    </svg>
  )
}

export function IconSave() {
  return (
    <svg {...iconProps}>
      <path d="M3.5 2h7L14 5.5v7a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 12.5v-9A1.5 1.5 0 0 1 3.5 2Z" />
      <path d="M5 2v4h5V2M5 14V9.5h6V14" />
    </svg>
  )
}

export function IconSun() {
  return (
    <svg {...iconProps}>
      <circle cx="8" cy="8" r="2.75" />
      <path d="M8 1v1.5M8 13.5V15M1 8h1.5M13.5 8H15M3 3l1.1 1.1M11.9 11.9 13 13M13 3l-1.1 1.1M4.1 11.9 3 13" />
    </svg>
  )
}

export function IconMoon() {
  return (
    <svg {...iconProps}>
      <path d="M14 9.5A6.2 6.2 0 0 1 6.5 2 6.1 6.1 0 1 0 14 9.5Z" />
    </svg>
  )
}

export function IconMonitor() {
  return (
    <svg {...iconProps}>
      <rect x="1.5" y="2.5" width="13" height="8.5" rx="1.5" />
      <path d="M5 14h6M8 11v3" />
    </svg>
  )
}

export function IconFile() {
  return (
    <svg {...iconProps}>
      <path d="M4.5 1.5h4.75L13 5.25V13a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 3 13V3a1.5 1.5 0 0 1 1.5-1.5Z" />
      <path d="M9 1.5v4h4" />
    </svg>
  )
}

export function IconNewFile() {
  return (
    <svg {...iconProps}>
      <path d="M7 14.5H4A1.5 1.5 0 0 1 2.5 13V3A1.5 1.5 0 0 1 4 1.5h4.5l3.5 3.5v2M8.5 1.5V5H12" />
      <path d="M11.5 9v5.5M8.75 11.75h5.5" />
    </svg>
  )
}

export function IconBoard() {
  return (
    <svg {...iconProps}>
      <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
      <path d="m4 10 2.7-3.6a.65.65 0 0 1 1.15.5l-.5 2.2a.65.65 0 0 0 1.1.6L11 7.5" />
    </svg>
  )
}

export function IconSync() {
  return (
    <svg {...iconProps}>
      <path d="M2.5 6a5.8 5.8 0 0 1 9.6-2L14 6m0-3.75V6h-3.75M13.5 10a5.8 5.8 0 0 1-9.6 2L2 10m0 3.75V10h3.75" />
    </svg>
  )
}

export function IconSearch() {
  return (
    <svg {...iconProps}>
      <circle cx="7" cy="7" r="4.75" />
      <path d="m10.5 10.5 3.5 3.5" />
    </svg>
  )
}

export function IconNewFolder() {
  return (
    <svg {...iconProps}>
      <path d="M6.5 13.5H3A1.5 1.5 0 0 1 1.5 12V4A1.5 1.5 0 0 1 3 2.5h3l2 2h5A1.5 1.5 0 0 1 14.5 6v1" />
      <path d="M11.5 9v5.5M8.75 11.75h5.5" />
    </svg>
  )
}

export function IconMore() {
  return (
    <svg {...iconProps} fill="currentColor" stroke="none">
      <circle cx="3" cy="8" r="1.15" />
      <circle cx="8" cy="8" r="1.15" />
      <circle cx="13" cy="8" r="1.15" />
    </svg>
  )
}

export function IconChevron({ direction }: { direction: 'left' | 'right' | 'down' | 'up' }) {
  const angle = { left: 180, right: 0, down: 90, up: -90 }[direction]
  return (
    <svg {...iconProps}>
      <path transform={`rotate(${angle} 8 8)`} d="m6 3.5 4.5 4.5L6 12.5" />
    </svg>
  )
}

export function IconClose() {
  return (
    <svg {...iconProps}>
      <path d="m3.5 3.5 9 9m0-9-9 9" />
    </svg>
  )
}

export function IconFontSize({ increase }: { increase: boolean }) {
  return (
    <svg {...iconProps}>
      <path d="m1.25 13 4-10 4 10M2.5 10H8M10 6h5" />
      {increase && <path d="M12.5 3.5v5" />}
    </svg>
  )
}

export function IconRename() {
  return (
    <svg {...iconProps}>
      <path d="m2 14 1-4 8-8a1.4 1.4 0 0 1 2 0l1 1a1.4 1.4 0 0 1 0 2l-8 8-4 1ZM9.5 3.5l3 3" />
    </svg>
  )
}

export function IconTrash() {
  return (
    <svg {...iconProps}>
      <path d="M1.75 4h12.5M6 4V1.75h4V4M3.5 4l.75 9a1.25 1.25 0 0 0 1.25 1.25h5A1.25 1.25 0 0 0 11.75 13l.75-9M6.5 7v4.25M9.5 7v4.25" />
    </svg>
  )
}
