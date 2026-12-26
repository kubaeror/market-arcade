import { useState } from 'react'
import { Link } from 'react-router-dom'
import { ChevronDown, ChevronUp, Newspaper, Radio, Wallet } from 'lucide-react'

import type { OfflineReport, OfflineReportSummary } from '../../api/types'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import type { SkuNameSource } from '../../lib/itemNames'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ErrorState } from '../ui/States'
import { SkeletonRows } from '../ui/Skeleton'
import { Modal } from '../ui/Modal'
import { OfflineReportDetails } from './offlineReport/OfflineReportDetails'
import { OfflineReportSummaryContent } from './offlineReport/OfflineReportSummaryContent'

export function OfflineReportModal({
  open,
  onClose,
  report,
  summary,
  loading,
  error,
  onRetry,
  onAck,
  acking,
  names,
}: {
  open: boolean
  onClose: () => void
  report: OfflineReport | null | undefined
  summary?: OfflineReportSummary | null
  loading: boolean
  error: unknown
  onRetry: () => void
  onAck: () => void
  acking: boolean
  names?: SkuNameSource
}) {
  const [showDetails, setShowDetails] = useState(false)

  useResetOnChange(open, () => {
    if (open) {
      setShowDetails(false)
    }
  })

  const dismiss = () => {
    if (report && !report.acknowledged) {
      onAck()
    }
    onClose()
  }

  const footer = (
    <div className="flex w-full flex-wrap items-center justify-between gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Link
          to="/news?tab=tape"
          onClick={dismiss}
          className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
        >
          <Radio className="size-3.5" aria-hidden /> Go to Tape
        </Link>
        <Link
          to="/news"
          onClick={dismiss}
          className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
        >
          <Newspaper className="size-3.5" aria-hidden /> Newsroom
        </Link>
        <Link
          to="/market"
          onClick={dismiss}
          className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
          title="Open Market to review your watchlist"
        >
          <Wallet className="size-3.5" aria-hidden /> Watchlist / Market
        </Link>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="ghost" size="sm" onClick={dismiss} disabled={acking}>
          Close
        </Button>
        <Button
          variant="secondary"
          size="sm"
          aria-expanded={showDetails}
          aria-controls="offline-report-details"
          onClick={() => setShowDetails((value) => !value)}
          rightIcon={
            showDetails ? (
              <ChevronUp className="size-4" aria-hidden />
            ) : (
              <ChevronDown className="size-4" aria-hidden />
            )
          }
        >
          {showDetails ? 'Hide details' : 'View details'}
        </Button>
      </div>
    </div>
  )

  return (
    <Modal
      open={open}
      onClose={dismiss}
      title={
        <span className="flex flex-wrap items-center gap-2">
          While you were away
          {report && (
            <Badge tone={report.acknowledged ? 'neutral' : 'lavender'}>
              {report.acknowledged ? 'Acknowledged' : 'Offline Report'}
            </Badge>
          )}
        </span>
      }
      description="Offline catch-up ran at x1. Here is what changed in the world and around your profile."
      size="xl"
      footer={footer}
    >
      {loading ? (
        <SkeletonRows rows={8} label="Loading offline report…" />
      ) : error ? (
        <ErrorState error={error} title="Offline report unavailable" onRetry={onRetry} compact />
      ) : !report && !summary ? (
        <p className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
          You were away too briefly to cross a game tick — no Offline Report was recorded. You can
          reopen the latest report any time from the profile menu.
        </p>
      ) : (
        <div className="space-y-4">
          <OfflineReportSummaryContent
            report={report}
            summary={summary}
            showDetails={showDetails}
            dismiss={dismiss}
          />

          {showDetails && report && (
            <div id="offline-report-details">
              <OfflineReportDetails report={report} names={names} />
            </div>
          )}

          {!showDetails && report && (
            <button
              type="button"
              aria-expanded={showDetails}
              aria-controls="offline-report-details"
              onClick={() => setShowDetails(true)}
              className={cn(
                'flex w-full items-center justify-center gap-1.5 rounded-control border border-line bg-bg/40 py-2 text-[11px] font-medium text-text2 transition-colors hover:border-line-strong hover:text-text',
              )}
            >
              Show fills, missed items, leaks, events and auto-file moves
              <ChevronDown className="size-3.5" aria-hidden />
            </button>
          )}
        </div>
      )}
    </Modal>
  )
}
