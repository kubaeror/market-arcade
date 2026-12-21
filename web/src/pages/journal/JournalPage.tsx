import { useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  ArrowRight,
  BookOpen,
  Download,
  Edit3,
  Lock,
  Plus,
  RefreshCw,
  Search,
  Tags,
  Trash2,
  X,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type { TradeJournalAnnotation } from '../../api/types'
import {
  useDeleteTradeJournalNote,
  useJournalSources,
  useSaveTradeJournalNote,
  useTradeJournal,
} from '../../hooks/journalQueries'
import { cn } from '../../lib/cn'
import {
  annotateEntries,
  annotationsById,
  buildJournalEntries,
  computeJournalStats,
  filterJournalEntries,
  journalEntriesToCsv,
  type JournalEntryView,
  type JournalRange,
} from '../../lib/journal'
import { formatPercentBps, formatQty, formatSignedUsd, formatUsd, formatDateTime, humanizeKey } from '../../lib/format'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge } from '../../components/ui/Badge'
import { Button, buttonClasses } from '../../components/ui/Button'
import { Modal } from '../../components/ui/Modal'
import { SearchInput } from '../../components/ui/SearchInput'
import { Select } from '../../components/ui/Select'
import { SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../../components/ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'
import { useToast } from '../../components/ui/ToastContext'

const TAG_LIMIT = 8
const TAG_LENGTH = 24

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

  const entries = useMemo<JournalEntryView[]>(() => {
    if (!profileId) return []
    const base = buildJournalEntries(profileId, tapeItems, quietItems, sources.me.data?.recent_journal ?? [])
    return annotateEntries(base, annotationsById(annotationList))
  }, [profileId, tapeItems, quietItems, annotationList, sources.me.data?.recent_journal])

  const allTags = useMemo(() => {
    const map = new Map<string, string>()
    for (const entry of entries) {
      for (const tag of entry.tags) {
        map.set(tag.toLowerCase(), tag)
      }
    }
    return [...map.values()].sort((a, b) => a.localeCompare(b))
  }, [entries])

  const [mountedAt] = useState(() => Date.now())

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

  const loading = (sources.me.isLoading || sources.tape.isLoading || sources.quiet.isLoading || journalQuery.isLoading) && entries.length === 0
  const quietLocked = Boolean(sources.me.data && !sources.cipherUnlocked) ||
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
    toast.success(`Exported ${filtered.length} journal entr${filtered.length === 1 ? 'y' : 'ies'} to CSV.`, 'CSV export')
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

  const hasFilters = tagFilter !== 'all' || venueFilter !== 'all' || range !== 'all' || search.trim() !== ''

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(57,208,195,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(245,196,81,0.11), transparent 62%), linear-gradient(125deg, #12171f 0%, #0d1117 62%, #12171f 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-cyan/35 bg-cyan/10 text-cyan shadow-[0_0_28px_-10px_rgba(57,208,195,0.8)]">
              <BookOpen className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-cyan/80">Private Trade Journal</p>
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
                <Badge tone="cyan">{entries.length} trade entr{entries.length === 1 ? 'y' : 'ies'}</Badge>
                <Badge tone="gold">{annotationList.length} annotated</Badge>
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

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
        <StatCard label="Entries in view" value={formatQty(filtered.length)} caption={`${entries.length} total loaded`} />
        <StatCard
          label="Known realized P&L"
          value={formatSignedUsd(stats.overall.pnlCents)}
          tone={stats.overall.pnlCents >= 0 ? 'profit' : 'loss'}
          caption={`${stats.overall.resolvedCount} entries with reported P&L`}
        />
        <StatCard
          label="Win rate"
          value={
            stats.overall.winRateBps != null
              ? formatPercentBps(stats.overall.winRateBps, { signed: false })
              : '—'
          }
          caption={`${stats.overall.wins}W · ${stats.overall.losses}L`}
        />
        <StatCard
          label="ROI on known results"
          value={stats.overall.roiBps != null ? formatPercentBps(stats.overall.roiBps) : '—'}
          tone={
            stats.overall.roiBps == null ? 'default' : stats.overall.roiBps >= 0 ? 'profit' : 'loss'
          }
          caption={`basis ${formatUsd(stats.overall.costCents)}`}
        />
        <StatCard
          label="Strategy tags"
          value={String(allTags.length)}
          caption={`${stats.byTag.length} tag buckets`}
        />
      </div>

      <section className="panel-surface overflow-hidden">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-gold">
              <Tags className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Filters</h2>
              <p className="text-[11px] text-text3">
                Filter entries by strategy tag, venue, date range or free-text search
              </p>
            </div>
          </div>
          {hasFilters && (
            <Button
              variant="ghost"
              size="sm"
              onClick={resetFilters}
              leftIcon={<X className="size-3.5" />}
            >
              Clear filters
            </Button>
          )}
        </header>
        <div className="grid gap-2.5 p-3.5 md:grid-cols-2 xl:grid-cols-[minmax(180px,1fr)_minmax(160px,0.9fr)_minmax(140px,0.7fr)_minmax(140px,0.7fr)_minmax(220px,1.3fr)]">
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Tag / strategy</span>
            <Select
              value={tagFilter}
              onChange={setTagFilter}
              size="sm"
              aria-label="Filter by journal tag"
              options={[
                { value: 'all', label: 'All tags' },
                ...allTags.map((tag) => ({ value: tag, label: tag })),
                { value: 'untagged', label: 'Untagged' },
              ]}
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Venue</span>
            <Select
              value={venueFilter}
              onChange={setVenueFilter}
              size="sm"
              aria-label="Filter by venue"
              options={[
                { value: 'all', label: 'All venues' },
                ...allVenues.map((venue) => ({
                  value: venue,
                  label: VENUE_LABEL[venue] ?? humanizeKey(venue),
                })),
              ]}
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Date range</span>
            <Select
              value={range}
              onChange={(value) => setRange(value as JournalRange)}
              size="sm"
              aria-label="Filter by date range"
              options={[
                { value: 'all', label: 'All time' },
                { value: '24h', label: 'Last 24h' },
                { value: '7d', label: 'Last 7d' },
                { value: '30d', label: 'Last 30d' },
              ]}
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Search</span>
            <SearchInput
              value={search}
              onChange={setSearch}
              placeholder="SKU, note, thesis, tag…"
              inputSize="sm"
              containerClassName="h-8"
            />
          </label>
          <div className="flex items-end">
            <div className="flex h-8 w-full items-center gap-1.5 rounded-control border border-line bg-bg/40 px-2.5 text-[10px] text-text3">
              <Search className="size-3.5 shrink-0" aria-hidden />
              {hasFilters
                ? `${filtered.length} of ${entries.length} entries match`
                : 'Showing all loaded journal entries'}
            </div>
          </div>
        </div>
      </section>

      <div className="grid gap-4 xl:grid-cols-[300px_minmax(0,1fr)] xl:items-start">
        <section className="panel-surface overflow-hidden">
          <header className="border-b border-line px-4 py-3">
            <h2 className="font-display text-sm font-semibold text-text">Stats by tag</h2>
            <p className="text-[11px] text-text3">
              Win rate, P&amp;L and ROI computed from filtered entries with reported results
            </p>
          </header>
          <div className="p-3.5">
            {stats.byTag.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                No tagged entries match these filters yet. Open an entry to add your first strategy
                tag.
              </p>
            ) : (
              <ul className="space-y-2">
                {stats.byTag.map((tag) => (
                  <li
                    key={tag.tag}
                    className={cn(
                      'rounded-card border px-3 py-2.5 text-[11px]',
                      tagFilter.toLowerCase() === tag.tag.toLowerCase()
                        ? 'border-cyan/40 bg-cyan/[0.05]'
                        : 'border-line bg-bg/35',
                    )}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <button
                        type="button"
                        onClick={() =>
                          setTagFilter((current) =>
                            current.toLowerCase() === tag.tag.toLowerCase()
                              ? 'all'
                              : tag.tag === 'untagged'
                                ? 'untagged'
                                : tag.tag,
                          )
                        }
                        className="font-display text-xs font-semibold text-text hover:text-cyan"
                      >
                        {tag.tag === 'untagged' ? 'Untagged' : tag.tag}
                      </button>
                      <Badge tone="neutral" mono>
                        {tag.count}
                      </Badge>
                    </div>
                    <div className="mt-1.5 grid grid-cols-3 gap-1.5 text-[10px]">
                      <div>
                        <p className="text-text3">Win rate</p>
                        <p className="num font-medium text-text">
                          {tag.winRateBps != null
                            ? formatPercentBps(tag.winRateBps, { signed: false, decimals: 0 })
                            : '—'}
                        </p>
                      </div>
                      <div>
                        <p className="text-text3">P&amp;L</p>
                        <p
                          className={cn(
                            'num font-medium',
                            tag.pnlCents >= 0 ? 'text-profit' : 'text-loss',
                          )}
                        >
                          {tag.resolvedCount > 0 ? formatSignedUsd(tag.pnlCents) : '—'}
                        </p>
                      </div>
                      <div>
                        <p className="text-text3">ROI</p>
                        <p className="num font-medium text-text">
                          {tag.roiBps != null ? formatPercentBps(tag.roiBps) : '—'}
                        </p>
                      </div>
                    </div>
                  </li>
                ))}
              </ul>
            )}
            <p className="mt-2.5 text-[10px] leading-relaxed text-text3">
              Public tape prints expose price and value but not realized cost basis; realized P&amp;L
              is reported where the API provides it (for example private Quiet Desk settlements).
              Entries without reported P&amp;L still count toward activity and tag totals.
            </p>
          </div>
        </section>

        <section className="panel-surface overflow-hidden">
          <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Trade entries</h2>
              <p className="text-[11px] text-text3">
                {filtered.length} entr{filtered.length === 1 ? 'y' : 'ies'} in view · click edit to
                add tags, notes and thesis
              </p>
            </div>
            <Link
              to="/replay"
              className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
            >
              Open Tape Replay <ArrowRight className="size-3" aria-hidden />
            </Link>
          </header>

          {loading ? (
            <div className="p-4">
              <SkeletonRows rows={8} />
            </div>
          ) : anyError ? (
            <div className="p-4">
              <ErrorState
                error={loadError}
                title="Journal data unavailable"
                onRetry={refreshAll}
                compact
              />
            </div>
          ) : entries.length === 0 ? (
            <div className="p-4">
              <EmptyState
                icon={<BookOpen className="size-5" />}
                title="No trades to journal yet"
                description="Once your profile fills an order on Market, VAULT730, Exchange for Wanted, Lot House or settles a Quiet Desk deal, the trade appears here automatically with its tags and notes."
                action={
                  <Link to="/market" className={buttonClasses('market', 'sm')}>
                    Open Market <ArrowRight className="size-3.5" aria-hidden />
                  </Link>
                }
              />
            </div>
          ) : filtered.length === 0 ? (
            <div className="p-4">
              <EmptyState
                icon={<Search className="size-5" />}
                title="No journal entries match these filters"
                description="Try clearing the tag, venue, date range or search filters to see your full trade history."
                action={
                  <Button variant="secondary" size="sm" onClick={resetFilters}>
                    Clear filters
                  </Button>
                }
              />
            </div>
          ) : (
            <Table>
              <THead>
                <TR>
                  <TH>Time</TH>
                  <TH>Venue</TH>
                  <TH>Item / deal</TH>
                  <TH>Side</TH>
                  <TH className="text-right">Qty</TH>
                  <TH className="text-right">Price</TH>
                  <TH className="text-right">Value</TH>
                  <TH className="text-right">P&amp;L</TH>
                  <TH>Tags &amp; notes</TH>
                  <TH className="text-right">Edit</TH>
                </TR>
              </THead>
              <TBody>
                {filtered.map((entry) => {
                  const isQuiet = entry.venue === 'quiet'
                  return (
                    <TR key={entry.id}>
                      <TD className="num whitespace-nowrap text-[11px] text-text3">
                        {formatDateTime(entry.atMs)}
                      </TD>
                      <TD>
                        <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-[9px]">
                          {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                        </Badge>
                        {entry.isPrivate && (
                          <span className="mt-1 flex items-center gap-1 text-[9px] text-text3">
                            <Lock className="size-2.5" aria-hidden /> private
                          </span>
                        )}
                      </TD>
                      <TD>
                        <div className="min-w-0">
                          {isQuiet ? (
                            <span className="block max-w-[220px] truncate text-xs font-medium text-text">
                              {entry.summary}
                            </span>
                          ) : (
                            <Link
                              to={`/market/${encodeURIComponent(entry.sku)}`}
                              className="block max-w-[220px] truncate text-xs font-medium text-text hover:text-cyan"
                              title={entry.sku}
                            >
                              {entry.sku}
                            </Link>
                          )}
                          <span className="num block max-w-[220px] truncate text-[9px] text-text3">
                            {entry.id}
                          </span>
                        </div>
                      </TD>
                      <TD>
                        <Badge
                          tone={
                            entry.side === 'buy'
                              ? 'cyan'
                              : entry.side === 'sell'
                                ? 'gold'
                                : 'neutral'
                          }
                          className="text-[9px] uppercase"
                        >
                          {entry.side}
                        </Badge>
                      </TD>
                      <TD className="num text-right">{formatQty(entry.qty)}</TD>
                      <TD className="num text-right">
                        {entry.priceCents != null ? formatUsd(entry.priceCents) : '—'}
                      </TD>
                      <TD className="num text-right">
                        {entry.valueCents != null ? formatUsd(entry.valueCents) : '—'}
                      </TD>
                      <TD
                        className={cn(
                          'num text-right',
                          entry.pnlCents == null
                            ? 'text-text3'
                            : entry.pnlCents >= 0
                              ? 'text-profit'
                              : 'text-loss',
                        )}
                      >
                        {entry.pnlCents != null ? formatSignedUsd(entry.pnlCents) : '—'}
                      </TD>
                      <TD>
                        <div className="flex max-w-[230px] flex-wrap gap-1">
                          {entry.tags.length === 0 && !entry.note && !entry.thesis ? (
                            <span className="text-[10px] text-text3">No annotations</span>
                          ) : (
                            <>
                              {entry.tags.slice(0, 3).map((tag) => (
                                <Badge key={tag} tone="cyan" className="px-1.5 py-0 text-[9px]">
                                  {tag}
                                </Badge>
                              ))}
                              {entry.tags.length > 3 && (
                                <span className="num text-[10px] text-text3">+{entry.tags.length - 3}</span>
                              )}
                              {entry.note && (
                                <span className="block w-full truncate text-[10px] text-text2">
                                  {entry.note}
                                </span>
                              )}
                              {entry.thesis && !entry.note && (
                                <span className="block w-full truncate text-[10px] text-text3">
                                  Thesis: {entry.thesis}
                                </span>
                              )}
                            </>
                          )}
                        </div>
                      </TD>
                      <TD className="text-right">
                        <div className="flex items-center justify-end gap-1">
                          <Button
                            variant="secondary"
                            size="xs"
                            onClick={() => setEditingId(entry.id)}
                            leftIcon={<Edit3 className="size-3" />}
                          >
                            Edit
                          </Button>
                          {!isQuiet && (
                            <Link
                              to={`/replay?sku=${encodeURIComponent(entry.sku)}&at=${entry.atMs}`}
                              className="inline-flex h-7 items-center rounded-lg border border-line px-2 text-[10px] font-semibold text-cyan hover:border-cyan/40 hover:bg-cyan/10"
                              title="Replay this trade on the tape timeline"
                            >
                              Replay
                            </Link>
                          )}
                        </div>
                      </TD>
                    </TR>
                  )
                })}
              </TBody>
            </Table>
          )}
        </section>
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

function JournalEntryEditor({
  entry,
  annotation,
  saving,
  deleting,
  onClose,
  onSave,
  onDelete,
}: {
  entry: JournalEntryView | null
  annotation: TradeJournalAnnotation | undefined
  saving: boolean
  deleting: boolean
  onClose: () => void
  onSave: (entryId: string, payload: { tags: string[]; note: string; thesis: string }) => void
  onDelete: (entryId: string) => void
}) {
  const [tags, setTags] = useState<string[]>([])
  const [tagInput, setTagInput] = useState('')
  const [note, setNote] = useState('')
  const [thesis, setThesis] = useState('')
  const [localError, setLocalError] = useState<string | null>(null)

  useEffect(() => {
    if (!entry) return
    setTags(entry.tags)
    setNote(entry.note)
    setThesis(entry.thesis)
    setTagInput('')
    setLocalError(null)
  }, [entry?.id])

  if (!entry) {
    return null
  }

  const addTag = () => {
    const trimmed = tagInput.trim()
    if (!trimmed) return
    if (trimmed.length > TAG_LENGTH) {
      setLocalError(`Tags must be at most ${TAG_LENGTH} characters.`)
      return
    }
    if (tags.some((tag) => tag.toLowerCase() === trimmed.toLowerCase())) {
      setTagInput('')
      return
    }
    if (tags.length >= TAG_LIMIT) {
      setLocalError(`At most ${TAG_LIMIT} tags per entry.`)
      return
    }
    setTags([...tags, trimmed])
    setTagInput('')
    setLocalError(null)
  }

  const hasAnnotation = Boolean(annotation && (annotation.tags.length > 0 || annotation.note || annotation.thesis))

  return (
    <Modal
      open={Boolean(entry)}
      onClose={onClose}
      size="md"
      title={
        <span className="flex flex-wrap items-center gap-2">
          <Edit3 className="size-4 text-cyan" aria-hidden /> Journal entry
          <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-[9px]">
            {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
          </Badge>
        </span>
      }
      description={
        <span className="block text-xs text-text3">
          {entry.summary} · {formatDateTime(entry.atMs)}
          {entry.valueCents != null ? ` · ${formatUsd(entry.valueCents)}` : ''}
        </span>
      }
      footer={
        <>
          {hasAnnotation && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => onDelete(entry.id)}
              loading={deleting}
              disabled={saving}
              leftIcon={<Trash2 className="size-3.5" />}
              className="mr-auto text-loss hover:bg-loss/10"
            >
              Remove annotation
            </Button>
          )}
          <Button variant="ghost" onClick={onClose} disabled={saving || deleting}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => onSave(entry.id, { tags, note, thesis })}
            loading={saving}
            disabled={deleting}
          >
            Save annotation
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {entry.isPrivate && (
          <p className="flex items-start gap-2 rounded-card border border-line bg-bg/45 px-3 py-2 text-[11px] leading-relaxed text-text3">
            <Lock className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            Private Quiet Desk settlement — details stay in your private history and never appear on
            the public Global Tape or pedigree.
          </p>
        )}

        <div>
          <p className="mb-1.5 text-xs font-medium text-text2">Strategy tags</p>
          <div className="flex flex-wrap gap-1.5">
            {tags.length === 0 && (
              <span className="text-[11px] text-text3">No tags yet — try Flip, Event play, Quiet exit, Craft.</span>
            )}
            {tags.map((tag) => (
              <span
                key={tag}
                className="inline-flex items-center gap-1 rounded-full border border-cyan/30 bg-cyan/10 px-2 py-0.5 text-[11px] text-cyan"
              >
                {tag}
                <button
                  type="button"
                  aria-label={`Remove tag ${tag}`}
                  onClick={() => setTags(tags.filter((value) => value !== tag))}
                  className="rounded p-0.5 hover:text-text"
                >
                  <X className="size-3" />
                </button>
              </span>
            ))}
          </div>
          <div className="mt-2 flex gap-2">
            <input
              type="text"
              value={tagInput}
              onChange={(event) => setTagInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault()
                  addTag()
                }
              }}
              maxLength={TAG_LENGTH + 8}
              placeholder="Add a tag and press Enter…"
              className="h-9 flex-1 rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none placeholder:text-text3 focus:border-cyan/50"
              aria-label="New strategy tag"
            />
            <Button variant="secondary" size="sm" onClick={addTag} leftIcon={<Plus className="size-3.5" />}>
              Add tag
            </Button>
          </div>
          <p className="mt-1 text-[10px] text-text3">
            {tags.length}/{TAG_LIMIT} tags · max {TAG_LENGTH} characters each · duplicates ignored
          </p>
        </div>

        <label className="block">
          <span className="mb-1.5 block text-xs font-medium text-text2">Note</span>
          <textarea
            value={note}
            onChange={(event) => setNote(event.target.value)}
            rows={3}
            maxLength={2000}
            placeholder="What happened on this trade? Execution, timing, mistakes…"
            className="w-full resize-y rounded-control border border-line bg-bg/70 px-3 py-2 text-xs leading-relaxed text-text outline-none placeholder:text-text3 focus:border-cyan/50"
          />
          <span className="num mt-0.5 block text-right text-[10px] text-text3">{note.length}/2000</span>
        </label>

        <label className="block">
          <span className="mb-1.5 block text-xs font-medium text-text2">Thesis</span>
          <textarea
            value={thesis}
            onChange={(event) => setThesis(event.target.value)}
            rows={3}
            maxLength={2000}
            placeholder="Why did you take the position? Catalysts, float, regime, invalidation…"
            className="w-full resize-y rounded-control border border-line bg-bg/70 px-3 py-2 text-xs leading-relaxed text-text outline-none placeholder:text-text3 focus:border-cyan/50"
          />
          <span className="num mt-0.5 block text-right text-[10px] text-text3">{thesis.length}/2000</span>
        </label>

        {localError && <InlineError error={new Error(localError)} />}
        <p className="text-[10px] leading-relaxed text-text3">
          Annotations persist per profile through the trade-journal API (PUT and DELETE
          /api/trade-journal/:entryId). They are cosmetic and never affect balances, valuation or
          league scores.
        </p>
      </div>
    </Modal>
  )
}

function StatCard({
  label,
  value,
  caption,
  tone = 'default',
}: {
  label: string
  value: string
  caption: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <article className="card-surface p-3.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-1 text-lg font-bold',
          tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
        )}
      >
        {value}
      </p>
      <p className="mt-1 text-[10px] text-text3">{caption}</p>
    </article>
  )
}
