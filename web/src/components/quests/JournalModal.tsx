import { useMemo, useState } from 'react'
import { Award, BookOpen, Flag, Route, ScrollText } from 'lucide-react'

import { useJournal } from '../../hooks/progressionQueries'
import { cn } from '../../lib/cn'
import { formatWorldTime, humanizeKey } from '../../lib/format'
import { questStatusMeta, romanAct } from '../../lib/quests'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { ProgressBar } from '../ui/ProgressBar'
import { InlineError } from '../ui/States'

type JournalFilter = 'all' | 'quest' | 'choice' | 'flag' | 'title' | 'path'

const FILTERS: Array<{ id: JournalFilter; label: string }> = [
  { id: 'all', label: 'All entries' },
  { id: 'quest', label: 'Quests' },
  { id: 'choice', label: 'Choices' },
  { id: 'flag', label: 'Flags' },
  { id: 'title', label: 'Titles' },
  { id: 'path', label: 'Paths' },
]

export function JournalModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const journalQuery = useJournal(open)
  const [filter, setFilter] = useState<JournalFilter>('all')
  const journal = journalQuery.data
  const story = useMemo(() => {
    const entries = journal?.story ?? []
    if (filter === 'all') {
      return entries
    }
    return entries.filter((entry) => entry.kind === filter)
  }, [journal?.story, filter])
  const setFlags = useMemo(() => (journal?.flags ?? []).filter((flag) => flag.set), [journal?.flags])
  const activePath = useMemo(
    () => journal?.paths.find((path) => path.active) ?? null,
    [journal?.paths],
  )
  const chapterProgress = journal
    ? Math.round((journal.campaign.completed_chapters.length / 16) * 100)
    : 0

  return (
    <Modal
      open={open}
      onClose={onClose}
      title="The Vault Files · Journal"
      description="Campaign choices, story flags, titles and path declarations recorded for your profile."
      size="xl"
      footer={
        <Button variant="secondary" onClick={onClose}>
          Close journal
        </Button>
      }
    >
      {journalQuery.isLoading ? (
        <p className="py-10 text-center text-xs text-text3">Loading The Vault Files…</p>
      ) : journalQuery.isError ? (
        <InlineError error={journalQuery.error} onRetry={() => void journalQuery.refetch()} />
      ) : !journal ? (
        <p className="py-10 text-center text-xs text-text3">Journal unavailable.</p>
      ) : (
        <div className="space-y-4">
          <div className="grid gap-3 lg:grid-cols-[minmax(0,1fr)_280px]">
            <div className="rounded-xl border border-line bg-bg/50 p-4">
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                  <p className="micro-label flex items-center gap-1.5 text-lavender/80">
                    <BookOpen className="size-3.5" aria-hidden /> Campaign
                  </p>
                  <h3 className="mt-1 font-display text-base font-semibold text-text">
                    Act {romanAct(journal.campaign.current_act)} · Chapter{' '}
                    {journal.campaign.current_chapter} / 16
                  </h3>
                  <p className="mt-1 text-[11px] text-text2">
                    {journal.campaign.completed_chapters.length} chapters completed ·{' '}
                    {journal.campaign.paths_unlocked ? 'Paths unlocked' : 'Paths unlock at chapter 8'} ·{' '}
                    {journal.campaign.legacy_unlocked ? 'Legacy contracts unlocked' : 'Legacy locked'}
                  </p>
                </div>
                <Badge tone={journal.campaign.paths_unlocked ? 'lavender-dim' : 'outline'}>
                  {chapterProgress}% campaign
                </Badge>
              </div>
              <ProgressBar value={chapterProgress} max={100} tone="lavender" size="sm" className="mt-3" />
              <div className="mt-3 flex flex-wrap gap-1.5">
                {Array.from({ length: 16 }, (_, index) => index + 1).map((chapter) => {
                  const completed = journal.campaign.completed_chapters.includes(chapter)
                  const current = chapter === journal.campaign.current_chapter
                  return (
                    <span
                      key={chapter}
                      title={
                        completed
                          ? `Chapter ${chapter} completed`
                          : current
                            ? `Chapter ${chapter} current`
                            : `Chapter ${chapter} locked`
                      }
                      className={cn(
                        'num flex size-7 items-center justify-center rounded-lg border text-[10px] font-semibold',
                        completed
                          ? 'border-profit/35 bg-profit/12 text-profit'
                          : current
                            ? 'border-lavender/50 bg-lavender/15 text-lavender'
                            : 'border-line text-text3',
                      )}
                    >
                      {chapter}
                    </span>
                  )
                })}
              </div>
            </div>

            <div className="space-y-3">
              <div className="rounded-xl border border-line bg-bg/50 p-3">
                <p className="micro-label flex items-center gap-1.5 text-text3">
                  <Route className="size-3.5" aria-hidden /> Active path
                </p>
                {activePath ? (
                  <>
                    <p className="mt-1 font-display text-sm font-semibold text-text">{activePath.name}</p>
                    <p className="mt-0.5 text-[10px] leading-relaxed text-text3">{activePath.fantasy}</p>
                    <Badge tone={activePath.capstone_completed ? 'profit' : 'lavender'} className="mt-1.5">
                      {activePath.capstone_completed ? 'Capstone completed' : 'Capstone in progress'}
                    </Badge>
                  </>
                ) : (
                  <p className="mt-1 text-[11px] text-text3">
                    No path declared yet. Visit the Paths tab to choose Architect, Curator, Syndicate or Signal.
                  </p>
                )}
              </div>
              <div className="rounded-xl border border-line bg-bg/50 p-3">
                <p className="micro-label flex items-center gap-1.5 text-text3">
                  <Award className="size-3.5" aria-hidden /> Titles earned ({journal.titles.length})
                </p>
                {journal.titles.length === 0 ? (
                  <p className="mt-1 text-[11px] text-text3">No titles yet — complete milestones and capstones.</p>
                ) : (
                  <div className="mt-1.5 flex flex-wrap gap-1">
                    {journal.titles.map((title) => (
                      <Badge key={title} tone="lavender">
                        {humanizeKey(title)}
                      </Badge>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </div>

          <section className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <h3 className="micro-label flex items-center gap-1.5 text-text3">
                <Flag className="size-3.5" aria-hidden /> Story flags
              </h3>
              <span className="text-[10px] text-text3">
                <span className="num text-text2">{setFlags.length}</span> set of {journal.flags.length}
              </span>
            </div>
            {journal.flags.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                No story flags are defined for this profile yet.
              </p>
            ) : (
              <div className="grid gap-1.5 sm:grid-cols-2">
                {journal.flags.map((flag) => (
                  <div
                    key={flag.id}
                    className={cn(
                      'flex items-start justify-between gap-2 rounded-lg border px-2.5 py-2 text-[11px]',
                      flag.set ? 'border-lavender-dim/30 bg-lavender-dim/6' : 'border-line bg-bg/40 opacity-70',
                    )}
                  >
                    <div className="min-w-0">
                      <p className="truncate font-semibold text-text">{humanizeKey(flag.id)}</p>
                      <p className="mt-0.5 text-[10px] leading-relaxed text-text3">
                        {flag.description || 'Story flag'}
                      </p>
                    </div>
                    <Badge tone={flag.set ? 'lavender-dim' : 'outline'} className="shrink-0">
                      {flag.set ? 'Set' : 'Unset'}
                    </Badge>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section className="space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="micro-label flex items-center gap-1.5 text-text3">
                <ScrollText className="size-3.5" aria-hidden /> Story timeline ({story.length})
              </h3>
              <div className="flex flex-wrap gap-1">
                {FILTERS.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => setFilter(item.id)}
                    aria-pressed={filter === item.id}
                    className={cn(
                      'rounded-full border px-2 py-0.5 text-[10px] transition-colors',
                      filter === item.id
                        ? 'border-lavender/40 bg-lavender/12 text-lavender'
                        : 'border-line text-text3 hover:text-text2',
                    )}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>
            {story.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line px-3 py-5 text-center text-[11px] text-text3">
                No journal entries match this filter. Complete quests, make choices and earn titles to fill The Vault
                Files.
              </p>
            ) : (
              <ol className="space-y-2">
                {story.map((entry) => (
                  <li key={entry.id} className="rounded-xl border border-line bg-bg/40 p-3">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge tone="outline">{humanizeKey(entry.kind)}</Badge>
                      {entry.quest_id && <span className="num text-[10px] text-text3">{entry.quest_id}</span>}
                      {entry.choice_id && (
                        <Badge tone="lavender" className="text-[9px]">
                          choice: {entry.choice_id}
                        </Badge>
                      )}
                      {entry.flag && (
                        <Badge tone="lavender-dim" className="text-[9px]">
                          flag: {entry.flag}
                        </Badge>
                      )}
                      <span className="ml-auto text-[10px] text-text3">
                        {formatWorldTime(entry.world_time_ms)}
                      </span>
                    </div>
                    <p className="mt-1.5 text-[11px] leading-relaxed whitespace-pre-line text-text2">{entry.text}</p>
                  </li>
                ))}
              </ol>
            )}
          </section>
          <p className="text-[10px] text-text3">
            Journal entries are appended chronologically and never reset when changing paths. Status labels:{' '}
            {['completed', 'claimed', 'active'].map((status) => (
              <span key={status} className="ml-1">
                {questStatusMeta(status).label}
              </span>
            ))}
          </p>
        </div>
      )}
    </Modal>
  )
}
