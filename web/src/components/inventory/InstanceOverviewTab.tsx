import { Clock3, Tag } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import {
  formatFloatMicro,
  formatRateBps,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { SOURCE_LABELS, inventoryLockStatusLabel, sourceLabel } from '../../lib/inventory'
import { prettySkuName } from '../../lib/skuDisplay'

export function InstanceOverviewTab({
  entry,
  lockerName,
  worldTimeMs,
}: {
  entry: InventoryItem
  lockerName: string
  worldTimeMs: number
}) {
  const isInstance = entry.kind === 'instance'
  const blockedByLock = entry.locked || entry.status !== 'available'
  return (
<div className="space-y-3" data-testid="instance-overview">
            <section className="rounded-card border border-line bg-bg/40 p-3">
              <h3 className="micro-label mb-2 text-text3">Metadata</h3>
              <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-[11px] sm:grid-cols-3">
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">SKU</dt>
                  <dd className="num mt-0.5 break-all text-text2">{entry.sku}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Base item</dt>
                  <dd className="num mt-0.5 break-all text-text2">{entry.base_id}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Category</dt>
                  <dd className="mt-0.5 text-text">{entry.category_name}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Rarity</dt>
                  <dd className="mt-0.5 text-text">{entry.rarity_name}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Collection</dt>
                  <dd className="mt-0.5 text-text2">{entry.collection_name ?? '—'}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Item type</dt>
                  <dd className="mt-0.5 text-text2 capitalize">
                    {entry.item_type ? humanizeKey(entry.item_type) : '—'}
                    {entry.container_type ? ` · ${humanizeKey(entry.container_type)}` : ''}
                  </dd>
                </div>
                {isInstance && (
                  <>
                    <div>
                      <dt className="text-[10px] tracking-wide text-text3 uppercase">Float</dt>
                      <dd className="num mt-0.5 text-text">{formatFloatMicro(entry.float_micro)}</dd>
                    </div>
                    <div>
                      <dt className="text-[10px] tracking-wide text-text3 uppercase">Wear / edition</dt>
                      <dd className="mt-0.5 text-text">
                        {[wearLabel(entry.wear), editionLabel(entry.edition)]
                          .filter(Boolean)
                          .join(' · ') || '—'}
                      </dd>
                    </div>
                    <div>
                      <dt className="text-[10px] tracking-wide text-text3 uppercase">Pattern</dt>
                      <dd className="mt-0.5 text-text2">
                        {entry.pattern_label ?? '—'}
                        {entry.pattern_tier ? ` · ${humanizeKey(entry.pattern_tier)}` : ''}
                      </dd>
                    </div>
                  </>
                )}
                {entry.is_container && (
                  <>
                    <div>
                      <dt className="text-[10px] tracking-wide text-text3 uppercase">Key required</dt>
                      <dd className="num mt-0.5 text-text2">{entry.container_key_sku ?? 'Keyless'}</dd>
                    </div>
                    <div>
                      <dt className="text-[10px] tracking-wide text-text3 uppercase">Keys owned</dt>
                      <dd className="num mt-0.5 text-text2">{entry.container_keys_owned ?? 0}</dd>
                    </div>
                    <div>
                      <dt className="text-[10px] tracking-wide text-text3 uppercase">Openable now</dt>
                      <dd className="num mt-0.5 text-text2">{entry.container_opens_available ?? 0}</dd>
                    </div>
                  </>
                )}
              </dl>
            </section>

            <section className="rounded-card border border-line bg-bg/40 p-3">
              <h3 className="micro-label mb-2 text-text3">Position &amp; ownership</h3>
              <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-[11px] sm:grid-cols-3">
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Unit cost basis</dt>
                  <dd className="num mt-0.5 text-text2">{formatUsd(entry.unit_cost_cents)}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Realized P&amp;L</dt>
                  <dd className="num mt-0.5 text-text3" title="Recorded in the trade journal / portfolio ledger">
                    —
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Source</dt>
                  <dd className="mt-0.5 text-text2">{sourceLabel(entry.source)}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Locker</dt>
                  <dd className="mt-0.5 text-text2">{lockerName}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Acquired</dt>
                  <dd className="num mt-0.5 text-text2">{formatWorldTime(entry.acquired_at_ms)}</dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Lock / status</dt>
                  <dd
                    className={cn(
                      'mt-0.5 inline-flex items-center gap-1',
                      blockedByLock ? 'text-warn' : 'text-profit',
                    )}
                  >
                    <Clock3 className="size-3" aria-hidden /> {inventoryLockStatusLabel(entry, worldTimeMs)}
                  </dd>
                </div>
                {entry.provenance_premium_bps != null && entry.provenance_premium_bps > 0 && (
                  <div>
                    <dt className="text-[10px] tracking-wide text-text3 uppercase">Provenance premium</dt>
                    <dd className="num mt-0.5 text-profit">+{formatRateBps(entry.provenance_premium_bps)}</dd>
                  </div>
                )}
              </dl>
              <p className="mt-2 text-[10px] leading-relaxed text-text3">
                Per-item realized P&amp;L is recorded on the portfolio ledger and trade journal when a
                sale settles; locked or listed rows cannot be sold until they unlock/leave escrow.
                Sources: {SOURCE_LABELS[entry.source] ?? entry.source}.
              </p>
            </section>

            <section className="rounded-card border border-line bg-bg/40 p-3">
              <h3 className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                <Tag className="size-3.5" aria-hidden /> Sticker slots
              </h3>
              {isInstance ? (
                <div className="grid grid-cols-4 gap-2">
                  {Array.from({ length: 4 }, (_, slot) => {
                    const sticker = entry.stickers.find((item) => item.slot === slot)
                    return (
                      <div
                        key={slot}
                        className={cn(
                          'flex min-h-[64px] flex-col items-center justify-center rounded-lg border px-1.5 py-2 text-center text-[10px]',
                          sticker
                            ? 'border-gold/35 bg-gold/[0.06] text-gold'
                            : 'border-dashed border-line text-text3',
                        )}
                      >
                        <span className="micro-label text-[9px] text-text3">Slot {slot + 1}</span>
                        <span className="mt-1 line-clamp-2 break-all">
                          {sticker ? prettySkuName(sticker.sticker_sku) : 'Empty'}
                        </span>
                        {sticker && (
                          <span className="num mt-0.5 text-[9px] text-text3">
                            basis {formatUsd(sticker.cost_basis_cents)}
                          </span>
                        )}
                      </div>
                    )
                  })}
                </div>
              ) : (
                <p className="text-[11px] text-text3">
                  Sticker slots apply to unique skin instances. Stackable items stay in stacks until
                  used.
                </p>
              )}
            </section>
          </div>
  )
}
