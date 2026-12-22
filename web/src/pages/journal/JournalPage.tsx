import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, BookOpen, Download, Lock, RefreshCw } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import {
  useDeleteTradeJournalNote,
  useJournalSources,
  useSaveTradeJournalNote,
  useTradeJournal,
} from '../../hooks/journalQueries'
import {
  annotateEntries,
  annotationsById,
  buildJournalEntries,
  computeJournalStats,
  filterJournalEntries,
  journalEntriesToCsv,
  type JournalRange,
} from '../../lib/journal'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { buttonClasses } from '../../components/ui/buttonClasses'
import { useToast } from '../../components/ui/ToastContext'
import { JournalEntriesTable } from '../../components/journal/JournalEntriesTable'
import { JournalEntryEditor } from '../../components/journal/JournalEntryEditor'
import { JournalFilters } from '../../components/journal/JournalFilters'
import { JournalSummaryCards } from '../../components/journal/JournalSummaryCards'
import { JournalTagStatsPanel } from '../../components/journal/JournalTagStatsPanel'

export function JournalPage() {
  const sources = useJournalSources(true)
  const journalQuery = useTradeJournal(true)
  const saveNote = useSaveTradeJournalNote()
  const deleteNote = useDeleteTradeJournalNote()
  const toast = useToast()

  const [tagFilter, setTagFilter] = useState('all')
  const [venueFilter, setVenueFilter] = useState('all')
  const [range, setRange] = useState<JournalRange>('all')
  const [search, setSearch] = useState('')
  const [editingId, setEditingId] = useState<string | null>(null)
  const [mountedAt] = useState(() => Date.now())

  const profileId = sources.me.data?.id ?? ''
  const tapeItems = useMemo(
    () => sources.tape.data?.items ?? [],
    [sources.tape.data?.items],
  )
  const quietItems = useMemo(
    () => sources.quiet.data?.items ?? [],
    [sources.quiet.data?.items],
  )
  const annotationList = useMemo(
    () => journalQuery.data?.items ?? [],
    [journalQuery.data?.items],
  )

  const entries = useMemo(() => {
    if (!profileId) return []
    const base = buildJournalEntries(profileId, tapeItems, quietItems)
    return annotateEntries(base, annotationsById(annotationList))
  }, [profileId, tapeItems, quietItems, annotationList])

  const allTags = useMemo(() => {
    const map = new Map<string, string>()
    for (const entry of entries) {
      for (const tag of entry.tags) {
        map.set(tag.toLowerCase(), tag)
      }
    }
    return [...map.values()].sort((a, b) => a.localeCompare(b))
  }, [entries])

  const allVenues = useMemo(() => {
    const set = new Set(entries.map((entry) => entry.venue))
    return [...set].sort()
  }, [entries])

  const filtered = useMemo(
    () =>
      filterJournalEntries(entries, {
        tag: tagFilter,
        venue: venueFilter,
        range,
        search,
        nowMs: sources.me.data ? mountedAt : undefined,
      }),
    [entries, tagFilter, venueFilter, range, search, sources.me.data, mountedAt],
  )

  const stats = useMemo(() => computeJournalStats(filtered), [filtered])
  const editingEntry = editingId ? entries.find((entry) => entry.id === editingId) ?? null : null

  const loading =
    (sources.me.isLoading ||
      sources.tape.isLoading ||
      sources.quiet.isLoading ||
      journalQuery.isLoading) &&
    entries.length === 0
  const quietLocked =
    Boolean(sources.me.data && !sources.cipherUnlocked) ||
    (isApiError(sources.quiet.error) && sources.quiet.error.code === 'contact_locked')
  const loadError = sources.me.error ?? sources.tape.error ?? journalQuery.error
  const anyError = !loading && entries.length === 0 && Boolean(loadError)

  const exportCsv = () => {
    if (filtered.length === 0) return
    const csv = journalEntriesToCsv(filtered)
    const blob = new Blob([`\uFEFF${csv}`], { type: 'text/csv;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const anchor = document.createElement('a')
    anchor.href = url
    anchor.download = `vault730-trade-journal-${profileId || 'profile'}.csv`
    document.body.appendChild(anchor)
    anchor.click()
    anchor.remove()
    URL.revokeObjectURL(url)
    toast.success(
      `Exported ${filtered.length} journal entr${filtered.length === 1 ? 'y' : 'ies'} to CSV.`,
      'CSV export',
    )
  }

  const refreshAll = () => {
    void sources.me.refetch()
    void sources.tape.refetch()
    void sources.quiet.refetch()
    void journalQuery.refetch()
  }

  const resetFilters = () => {
    setTagFilter('all')
    setVenueFilter('all')
    setRange('all')
    setSearch('')
  }

  const hasFilters =
    tagFilter !== 'all' || venueFilter !== 'all' || range !== 'all' || search.trim() !== ''

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(183,167,255,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(128,108,245,0.11), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
              <BookOpen className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender-dim/80">Private Trade Journal</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Your trades, tags, notes and thesis.
              </h1>
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">
                Built from public Global Tape fills involving your profile plus private Quiet Desk
                history — entirely private. Overlay strategy tags, notes and a thesis; filter by
                tag, venue, date range or text; track per-tag win rate, P&amp;L and ROI; export any
                view to CSV.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="lavender-dim">{entries.length} trade entr{entries.length === 1 ? 'y' : 'ies'}</Badge>
                <Badge tone="lavender">{annotationList.length} annotated</Badge>
                <Badge tone="neutral" className="gap-1">
                  <Lock className="size-3" aria-hidden /> Private profile data
                </Badge>
                {quietLocked && (
                  <Badge tone="warn">Quiet Desk history locked — unlock Cipher to include private deals</Badge>
                )}
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="primary"
              size="sm"
              onClick={exportCsv}
              disabled={filtered.length === 0}
              leftIcon={<Download className="size-3.5" />}
            >
              Export CSV
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={refreshAll}
              loading={sources.tape.isFetching || journalQuery.isFetching}
              leftIcon={<RefreshCw className="size-3.5" />}
            >
              Refresh
            </Button>
            <Link to="/portfolio?tab=journal" className={buttonClasses('ghost', 'sm')}>
              Portfolio <ArrowRight className="size-3.5" aria-hidden />
            </Link>
          </div>
        </div>
      </section>

      <JournalSummaryCards
        entriesCount={entries.length}
        filteredCount={filtered.length}
        tagCount={allTags.length}
        bucketCount={stats.byTag.length}
        stats={stats}
      />

      <JournalFilters
        tagFilter={tagFilter}
        venueFilter={venueFilter}
        range={range}
        search={search}
        allTags={allTags}
        allVenues={allVenues}
        hasFilters={hasFilters}
        filteredCount={filtered.length}
        entriesCount={entries.length}
        onTagChange={setTagFilter}
        onVenueChange={setVenueFilter}
        onRangeChange={setRange}
        onSearchChange={setSearch}
        onReset={resetFilters}
      />

      <div className="grid gap-4 xl:grid-cols-[300px_minmax(0,1fr)] xl:items-start">
        <JournalTagStatsPanel stats={stats} tagFilter={tagFilter} onTagSelect={setTagFilter} />
        <JournalEntriesTable
          filtered={filtered}
          entriesCount={entries.length}
          loading={loading}
          anyError={anyError}
          loadError={loadError}
          onRetry={refreshAll}
          onEdit={setEditingId}
          onResetFilters={resetFilters}
        />
      </div>

      <JournalEntryEditor
        entry={editingEntry}
        annotation={editingEntry ? annotationList.find((note) => note.entry_id === editingEntry.id) : undefined}
        saving={saveNote.isPending}
        deleting={deleteNote.isPending}
        onClose={() => setEditingId(null)}
        onSave={(entryId, payload) => {
          saveNote.mutate(
            { entryId, body: payload },
            {
              onSuccess: () => {
                toast.success('Journal annotation saved to your profile.', 'Journal updated')
                setEditingId(null)
              },
              onError: (err) => toast.error(errorMessage(err), 'Could not save annotation'),
            },
          )
        }}
        onDelete={(entryId) => {
          deleteNote.mutate(entryId, {
            onSuccess: () => {
              toast.info('Journal annotation removed.', 'Annotation deleted')
              setEditingId(null)
            },
            onError: (err) => toast.error(errorMessage(err), 'Could not remove annotation'),
          })
        }}
      />
    </div>
  )
}
