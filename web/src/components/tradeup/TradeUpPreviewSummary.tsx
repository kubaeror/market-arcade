import { AlertTriangle, ChevronRight, Layers, ShieldAlert, Sparkles } from 'lucide-react'

import type { TradeUpPreviewResponse } from '../../api/types'
import { COLLECTION_OPTIONS, editionLabel, rarityLabel, wearLabel } from '../../lib/catalogFacets'
import { formatDuration, formatPercentBps, formatUsd, humanizeKey } from '../../lib/format'
import { formatNormalizedFloatPercent } from '../../lib/vault'
import { SkeletonRows } from '../ui/Skeleton'

export function collectionLabel(collection: string | null): string {
  if (!collection) {
    return 'Shared knife / glove pool'
  }
  return (
    COLLECTION_OPTIONS.find((option) => option.value === collection)?.label ??
    humanizeKey(collection.replace(/^collection-set-/, '').replace(/-/g, ' '))
  )
}

/** Deterministic server-rendered trade-up preview: shares, outputs, EV and float. */
export function TradeUpPreviewSummary({
  preview,
  loading,
}: {
  preview: TradeUpPreviewResponse | null
  loading: boolean
}) {
  if (loading && !preview) {
    return <SkeletonRows rows={8} />
  }
  if (!preview) {
    return (
      <div className="rounded-card border border-dashed border-line px-3 py-6 text-center text-xs leading-relaxed text-text3">
        Fill all contract slots to compute collection shares, normalized float mapping, possible
        outputs and EV from the server preview.
      </div>
    )
  }

  const sortedOutputs = [...preview.possible_outputs].sort(
    (a, b) =>
      b.probability_bps - a.probability_bps ||
      b.estimated_value_cents - a.estimated_value_cents,
  )

  return (
    <div className="space-y-3.5" data-testid="tradeup-preview">
      <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-3">
        <div className="rounded-card border border-lavender/25 bg-lavender/[0.035] px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Contract EV</p>
          <p className="num mt-0.5 text-base font-bold text-lavender">{formatUsd(preview.ev_cents)}</p>
          <p className="num text-[10px] text-text3">
            basis {formatUsd(preview.input_cost_basis_cents)}
          </p>
        </div>
        <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Normalized float avg</p>
          <p className="num mt-0.5 text-sm font-semibold text-text">
            {formatNormalizedFloatPercent(preview.normalized_float_avg_micro)}
          </p>
          <p className="text-[10px] text-text3">maps to output min–max range</p>
        </div>
        <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Output</p>
          <p className="mt-0.5 text-sm font-semibold text-text">
            {rarityLabel(preview.output_rarity)}
          </p>
          <p className="text-[10px] text-text3">
            {preview.contract_kind === 'covert' ? 'Knife / Glove' : 'Next rarity up'} ·{' '}
            {editionLabel(preview.edition) ?? preview.edition}
          </p>
        </div>
        <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Inputs</p>
          <p className="num mt-0.5 text-sm font-semibold text-text">
            {preview.instance_ids.length} / {preview.required_inputs}
          </p>
          <p className="text-[10px] text-text3 capitalize">
            {preview.rarity.replace(/_/g, ' ')}
          </p>
        </div>
        <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Outcome lock</p>
          <p className="num mt-0.5 text-sm font-semibold text-text">
            {formatDuration(preview.lock_ms)}
          </p>
          <p className="text-[10px] text-text3">reward lock applied to output</p>
        </div>
        <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Possible outcomes</p>
          <p className="num mt-0.5 text-sm font-semibold text-text">
            {preview.possible_outputs.length}
          </p>
          <p className="text-[10px] text-text3">
            {preview.stat_trak ? 'StatTrak contract' : 'Non-StatTrak contract'}
          </p>
        </div>
      </div>

      <div>
        <h3 className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
          <Layers className="size-3.5" aria-hidden /> Collection shares
        </h3>
        {preview.collections.length === 0 ? (
          <p className="text-[11px] text-text3">No eligible collection shares.</p>
        ) : (
          <ul className="space-y-1.5">
            {preview.collections.map((share) => (
              <li
                key={share.collection ?? 'shared'}
                className="rounded-lg border border-line/80 bg-bg/40 px-2.5 py-2"
              >
                <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                  <span className="min-w-0 truncate text-text2">
                    {collectionLabel(share.collection)}
                    <span className="num ml-1.5 text-[10px] text-text3">
                      {share.inputs} input{share.inputs === 1 ? '' : 's'} ·{' '}
                      {share.eligible_outputs} output{share.eligible_outputs === 1 ? '' : 's'}
                    </span>
                  </span>
                  <span className="num font-semibold text-lavender">
                    {formatPercentBps(share.probability_bps, { signed: false, decimals: 2 })}
                  </span>
                </div>
                <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-white/8">
                  <div
                    className="h-full rounded-full bg-gradient-to-r from-[#d6d9ff] to-lavender"
                    style={{ width: `${Math.min(100, share.probability_bps / 100)}%` }}
                  />
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div>
        <h3 className="micro-label mb-1.5 text-text3">
          Possible outcomes · prices use current FVM
        </h3>
        <div className="max-h-[min(38vh,340px)] overflow-y-auto rounded-card border border-line">
          <table className="w-full text-[11px]">
            <thead className="sticky top-0 z-10 bg-raised/95 text-[9px] tracking-wide text-text3 uppercase backdrop-blur">
              <tr>
                <th className="px-2 py-1.5 text-left font-medium">Outcome</th>
                <th className="px-2 py-1.5 text-right font-medium">Chance</th>
                <th className="px-2 py-1.5 text-right font-medium">Est. value</th>
                <th className="px-2 py-1.5 text-right font-medium">EV share</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-line/70">
              {sortedOutputs.map((output, index) => {
                const evShare = Math.round(
                  (output.estimated_value_cents * output.probability_bps) / 10_000,
                )
                return (
                  <tr key={`${output.sku}-${index}`}>
                    <td className="px-2 py-1.5">
                      <p className="font-medium text-text">{output.name}</p>
                      <p className="text-[10px] text-text3">
                        {[wearLabel(output.wear), editionLabel(output.edition)]
                          .filter(Boolean)
                          .join(' · ')}{' '}
                        · {(output.float_micro / 1_000_000).toFixed(4)}
                      </p>
                    </td>
                    <td className="num px-2 py-1.5 text-right text-text">
                      {formatPercentBps(output.probability_bps, { signed: false, decimals: 2 })}
                    </td>
                    <td className="num px-2 py-1.5 text-right text-text2">
                      {formatUsd(output.estimated_value_cents)}
                    </td>
                    <td className="num px-2 py-1.5 text-right text-lavender">
                      {formatUsd(evShare)}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      </div>

      <p className="flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.04] p-2.5 text-[11px] text-warn">
        <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        Irreversible: signing consumes all {preview.required_inputs} input instances permanently; the
        forged output receives a {formatDuration(preview.lock_ms)} lock and no refunds are possible.
      </p>
      <p className="flex items-start gap-1.5 text-[10px] leading-relaxed text-text3">
        <ShieldAlert className="mt-0.5 size-3 shrink-0" aria-hidden />
        All inputs must share rarity and StatTrak status, be unlocked/unescrowed, not Souvenir or
        Contraband, and every input collection must have an eligible output.
      </p>
      {preview.possible_outputs.length === 0 && (
        <p className="flex items-start gap-1.5 text-[11px] text-loss">
          <Sparkles className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          No eligible outputs for this input combination — adjust the contract.
        </p>
      )}
      <p className="flex items-center gap-1 text-[10px] text-text3">
        <ChevronRight className="size-3" aria-hidden /> Share totals sum to 100% · outputs roll
        deterministically on the server when you sign.
      </p>
    </div>
  )
}
