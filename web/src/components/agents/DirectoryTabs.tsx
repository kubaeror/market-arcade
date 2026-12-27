import { Link } from 'react-router-dom'

/** Shared directory/legacy-hall section tabs (keeps T31 directory intact). */
export function DirectoryTabs({ active }: { active: 'directory' | 'legacy' }) {
  const base =
    'inline-flex items-center rounded-control px-3 py-1.5 font-display text-[11px] font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender'
  return (
    <nav aria-label="Agent directory sections" className="flex flex-wrap items-center gap-1.5">
      <Link
        to="/directory"
        aria-current={active === 'directory' ? 'page' : undefined}
        className={`${base} ${
          active === 'directory'
            ? 'bg-lavender/15 text-lavender-dim'
            : 'text-text2 hover:bg-raised hover:text-text'
        }`}
      >
        Firm directory
      </Link>
      <Link
        to="/legacy-hall"
        aria-current={active === 'legacy' ? 'page' : undefined}
        className={`${base} ${
          active === 'legacy'
            ? 'bg-lavender/15 text-lavender-dim'
            : 'text-text2 hover:bg-raised hover:text-text'
        }`}
      >
        Legacy hall
      </Link>
    </nav>
  )
}
