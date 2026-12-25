import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, BookOpen, Download, Tags } from 'lucide-react'

import { useTradeJournal } from '../../hooks/journalQueries'
import { formatDateTime, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/buttonClasses'
import { Panel } from '../ui/Card'
import { SkeletonRows } from '../ui/Skeleton'

export function PortfolioJournalTab() {
  const journalQuery = useTradeJournal(true)
  const notes = [...(journalQuery.data?.items ?? [])].sort(
    (a, b) => b.updated_at_ms - a.updated_at_ms,
  )
  const tagged = notes.filter((note) => note.tags.length > 0).length

  return (
    <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_340px] xl:items-start">
      <Panel
        title="Private Trade Journal"
        subtitle="Your trades, strategy tags, notes and thesis — persisted per profile"
        icon={<BookOpen className="size-4" aria-hidden />}
        tone="lavender-dim"
        action={
          <Link to="/journal" className={buttonClasses('primary', 'sm')}>
            Open Trade Journal <ArrowRight className="size-3.5" aria-hidden />
          </Link>
        }
      >
        <div className="space-y-3 text-xs leading-relaxed text-text2">
          <p>
            The trade journal combines public Global Tape prints involving your profile with private
            Quiet Desk history, then lets you overlay strategy tags, free-form notes and a thesis.
            Filter by tag, venue, date range or search text; export any view to CSV in the browser.
          </p>
          <div className="grid gap-2 sm:grid-cols-3">
            <FeatureCard
              icon={<Tags className="size-4" aria-hidden />}
              title="Tags & stats"
              text="Per-tag count, win rate, realized P&L and ROI from entries with server-reported results."
            />
            <FeatureCard
              icon={<BookOpen className="size-4" aria-hidden />}
              title="Notes & thesis"
              text="Annotate each fill with the reasoning behind it. Saved through the profile-scoped journal API."
            />
            <FeatureCard
              icon={<Download className="size-4" aria-hidden />}
              title="CSV export"
              text="Download the filtered journal with tags, notes, thesis and P&L columns for offline review."
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="info">{notes.length} annotated entr{notes.length === 1 ? 'y' : 'ies'}</Badge>
            <Badge tone="lavender">{tagged} tagged</Badge>
            <Link
              to="/journal"
              className="inline-flex items-center gap-1 text-[11px] font-semibold text-lavender-dim hover:underline"
            >
              Open full journal <ArrowRight className="size-3" aria-hidden />
            </Link>
          </div>
        </div>
      </Panel>

      <div className="space-y-4">
        <Panel
          title="Recent annotations"
          subtitle="Latest persisted notes and tags"
          icon={<Tags className="size-4" aria-hidden />}
        >
          {journalQuery.isLoading && !journalQuery.data ? (
            <SkeletonRows rows={4} label="Loading journal entries…" />
          ) : notes.length === 0 ? (
            <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
              No journal annotations yet. Open the journal, choose a trade and add strategy tags or a
              thesis note — they persist with your profile.
            </p>
          ) : (
            <ul className="space-y-2">
              {notes.slice(0, 5).map((note) => (
                <li key={note.entry_id} className="rounded-card border border-line bg-bg/35 px-3 py-2 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="num text-[11px] font-medium text-text">{note.entry_id}</span>
                    <span className="num text-[10px] text-text3">
                      {formatDateTime(note.updated_at_ms)}
                    </span>
                  </div>
                  {note.tags.length > 0 && (
                    <div className="mt-1 flex flex-wrap gap-1">
                      {note.tags.map((tag) => (
                        <Badge key={tag} tone="info" className="px-1.5 py-0 text-micro">
                          {humanizeKey(tag)}
                        </Badge>
                      ))}
                    </div>
                  )}
                  {note.note && <p className="mt-1 line-clamp-2 text-[11px] text-text2">{note.note}</p>}
                  {note.thesis && (
                    <p className="mt-1 line-clamp-2 text-[11px] text-text3">Thesis: {note.thesis}</p>
                  )}
                </li>
              ))}
            </ul>
          )}
        </Panel>
        <Panel
          title="The Vault Files"
          subtitle="Campaign choices and story journal live in Quests"
          icon={<BookOpen className="size-3.5" aria-hidden />}
        >
          <p className="text-[11px] leading-relaxed text-text3">
            Story choices, flags and quest journal entries are recorded separately in The Vault
            Files under the Quests page.
          </p>
          <Link
            to="/quests"
            className="mt-2 inline-flex items-center gap-1 text-[11px] font-semibold text-lavender hover:underline"
          >
            Open Quests <ArrowRight className="size-3" aria-hidden />
          </Link>
        </Panel>
      </div>
    </div>
  )
}

function FeatureCard({
  icon,
  title,
  text,
}: {
  icon: ReactNode
  title: string
  text: string
}) {
  return (
    <div className="rounded-card border border-line bg-bg/40 p-3">
      <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
        <span className="text-lavender-dim">{icon}</span> {title}
      </p>
      <p className="mt-1 text-[11px] leading-relaxed text-text3">{text}</p>
    </div>
  )
}
