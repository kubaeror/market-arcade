import { Link } from 'react-router-dom'
import { ArrowRight, PlayCircle } from 'lucide-react'

import { cn } from '../../lib/cn'
import { formatQty, formatUsd, formatWorldTime } from '../../lib/format'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { ListWindowControls } from '../ui/ListWindowControls'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { PrintTags } from '../market/PrintTags'
import { TAPE_MAX_ROWS, type TapeTabModel } from './useTapeTab'

interface TapeListProps {
  entries: TapeTabModel['entries']
  visibleEntries: TapeTabModel['visibleEntries']
  total: number
  lookup: TapeTabModel['lookup']
  meId: string
  handle: (id: string) => string
  listRef: TapeTabModel['listRef']
  handleTapeScroll: () => void
  tapeQuery: TapeTabModel['tapeQuery']
}

export function TapeList({
  entries,
  visibleEntries,
  total,
  lookup,
  meId,
  handle,
  listRef,
  handleTapeScroll,
  tapeQuery,
}: TapeListProps) {
  return (
    <>
      <div
        ref={listRef}
        onScroll={handleTapeScroll}
        data-testid="tape-list"
        className="max-h-[70vh] overflow-y-auto"
      >
        <Table>
          <THead>
            <TR>
              <TH>Time</TH>
              <TH>Venue</TH>
              <TH>Item</TH>
              <TH className="text-right">Qty</TH>
              <TH className="text-right">Price</TH>
              <TH className="text-right">Value</TH>
              <TH>Buyer → Seller</TH>
              <TH className="text-right">Replay</TH>
            </TR>
          </THead>
          <TBody>
            {visibleEntries.map((entry) => {
            const detail = lookup.get(entry.sku)
            const displayName = itemDisplayName({ name: detail?.name, sku: entry.sku })
            return (
              <TR
                key={entry.id}
                className={cn(
                  entry.big_print &&
                    'bg-lavender/[0.055] hover:bg-lavender/[0.08]',
                )}
              >
                <TD className="num whitespace-nowrap text-micro text-text3">
                  {formatWorldTime(entry.world_time_ms)}
                </TD>
                <TD>
                  <div className="flex flex-wrap items-center gap-1">
                    <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-micro">
                      {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                    </Badge>
                    {entry.big_print && (
                      <Badge tone="lavender" className="text-micro font-bold">
                        BIG PRINT
                      </Badge>
                    )}
                    <PrintTags side={entry.side} relatedIds={entry.related_ids} />
                  </div>
                </TD>
                <TD>
                  <div className="flex items-center gap-2">
                    <ItemImage
                      image={detail?.image}
                      alt={displayName}
                      className="size-8 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                    />
                    <div className="min-w-0">
                      <Link
                        to={`/market/${encodeURIComponent(entry.sku)}`}
                        className="block max-w-[220px] truncate text-xs font-medium text-text hover:text-lavender-dim"
                        title={`${displayName} · ${entry.sku}`}
                      >
                        {displayName}
                      </Link>
                    </div>
                  </div>
                </TD>
                <TD className="num text-right">{formatQty(entry.qty)}</TD>
                <TD className="num text-right font-medium text-text">
                  {formatUsd(entry.unit_price_cents)}
                </TD>
                <TD className="num text-right font-medium text-text">
                  {formatUsd(entry.gross_cents)}
                </TD>
                <TD className="max-w-[220px]">
                  <span className="flex items-center gap-1.5 text-micro">
                    <span
                      className={cn(
                        'truncate',
                        entry.buyer_id === meId ? 'font-semibold text-lavender-dim' : 'text-text2',
                      )}
                      title={entry.buyer_id}
                    >
                      {handle(entry.buyer_id)}
                    </span>
                    <ArrowRight className="size-3 shrink-0 text-text3" aria-hidden />
                    <span
                      className={cn(
                        'truncate',
                        entry.seller_id === meId ? 'font-semibold text-lavender' : 'text-text2',
                      )}
                      title={entry.seller_id}
                    >
                      {handle(entry.seller_id)}
                    </span>
                  </span>
                </TD>
                <TD className="text-right">
                  <Link
                    to={`/replay?sku=${encodeURIComponent(entry.sku)}&at=${entry.world_time_ms}`}
                    className="inline-flex items-center gap-1 rounded-lg border border-line px-2 py-1 text-micro font-semibold text-lavender-dim transition-colors hover:border-lavender-dim/40 hover:bg-lavender-dim/10"
                    title="Replay this print on the tape timeline"
                    aria-label={`Replay ${displayName} print from ${formatWorldTime(entry.world_time_ms)}`}
                  >
                    <PlayCircle className="size-3.5" aria-hidden /> Replay
                  </Link>
                </TD>
              </TR>
            )
          })}
          </TBody>
        </Table>
      </div>
      {entries.length > TAPE_MAX_ROWS && (
        <p className="border-t border-line px-4 py-2 text-micro text-text3" role="note">
          Showing the newest {TAPE_MAX_ROWS} of {entries.length} loaded prints. Refine filters
          or load another view for older prints.
        </p>
      )}
      <ListWindowControls
        visible={visibleEntries.length}
        total={
          entries.length > TAPE_MAX_ROWS
            ? visibleEntries.length
            : Math.max(visibleEntries.length, total)
        }
        step={50}
        hasMore={Boolean(tapeQuery.hasNextPage)}
        onShowMore={() => void tapeQuery.fetchNextPage()}
        loadingMore={tapeQuery.isFetchingNextPage}
        stale={tapeQuery.isFetching && Boolean(tapeQuery.data)}
        staleLabel="Refreshing tape — showing the last loaded prints…"
        loadMoreLabel="Load more prints"
        itemLabel="prints"
        ariaLabel="Global tape pagination"
      />
    </>
  )
}
