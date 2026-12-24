import { ShieldAlert, Sparkles } from 'lucide-react'

import type { TradeUpPreviewResponse } from '../../api/types'
import { rarityLabel } from '../../lib/enumLabels'
import { formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { TradeUpPreviewSummary } from './TradeUpPreviewSummary'

/** Sticky server preview / sign-contract panel for desktop Trade-Up builder. */
export function TradeUpPreviewAside({
  preview,
  previewFresh,
  previewLoading,
  previewError,
  selectionComplete,
  selectedCount,
  requiredSlots,
  submitting,
  onRecomputePreview,
  onSign,
}: {
  preview: TradeUpPreviewResponse | null
  previewFresh: boolean
  previewLoading: boolean
  previewError: unknown
  selectionComplete: boolean
  selectedCount: number
  requiredSlots: number
  submitting: boolean
  onRecomputePreview: () => void
  onSign: () => void
}) {
  return (
    <aside className="min-w-0 space-y-4 xl:sticky xl:top-[var(--shell-sticky-top)]">
      <section className="panel-surface p-3.5">
        <header className="mb-3 flex items-center justify-between gap-2">
          <div>
            <h2 className="font-display text-sm font-semibold tracking-tight text-text">
              Server preview
            </h2>
            <p className="mt-0.5 text-micro text-text3">
              {previewFresh
                ? `Rarity ${rarityLabel(preview?.rarity ?? '')} → ${rarityLabel(preview?.output_rarity ?? '')}`
                : 'Preview appears once all slots are filled'}
            </p>
          </div>
          {previewFresh && previewError == null && <Badge tone="profit">Preview fresh</Badge>}
        </header>

        <div className="hidden xl:block">
          <TradeUpPreviewSummary preview={previewFresh ? preview : null} loading={previewLoading} />
        </div>

        <div className="mt-3 space-y-2 border-t border-line pt-3">
          {!previewFresh && selectedCount === requiredSlots && previewLoading && (
            <p className="text-micro text-text3">Computing server preview…</p>
          )}
          {selectionComplete && previewError == null && !previewFresh && !previewLoading && (
            <p className="text-micro text-text3">
              Waiting for deterministic server preview before the contract can be signed.
            </p>
          )}
          {selectedCount === requiredSlots &&
            previewError == null &&
            !previewFresh &&
            !previewLoading && (
              <div className="flex flex-wrap gap-2">
                <Button variant="secondary" size="sm" onClick={onRecomputePreview}>
                  Recompute preview
                </Button>
              </div>
            )}
          {selectedCount > 0 && selectedCount < requiredSlots && (
            <p className="flex items-center gap-1.5 text-micro text-text3">
              <ShieldAlert className="size-3.5" aria-hidden />
              {requiredSlots - selectedCount} slot
              {requiredSlots - selectedCount === 1 ? '' : 's'} still empty.
            </p>
          )}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="num text-micro text-text3">
              {previewFresh && preview ? (
                <>
                  Expected EV{' '}
                  <span className="font-semibold text-lavender">{formatUsd(preview.ev_cents)}</span>{' '}
                  · collection shares sum to 100%
                </>
              ) : (
                'Sign is enabled only with a fresh server preview.'
              )}
            </span>
            <Button
              variant="primary"
              size="md"
              disabled={
                !previewFresh ||
                previewLoading ||
                previewError != null ||
                !selectionComplete ||
                submitting
              }
              onClick={onSign}
              leftIcon={<Sparkles className="size-4" />}
            >
              Sign contract
            </Button>
          </div>
        </div>
      </section>
    </aside>
  )
}
