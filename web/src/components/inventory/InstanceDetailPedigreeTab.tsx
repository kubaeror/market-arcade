import { Link } from 'react-router-dom'
import { ExternalLink } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { PedigreePanel, RecentTradesList } from './PedigreePanel'

export function InstanceDetailPedigreeTab({
  entry,
  isInstance,
  instanceId,
  trades,
  loading,
  error,
}: {
  entry: InventoryItem
  isInstance: boolean
  instanceId: string
  trades: Parameters<typeof RecentTradesList>[0]['trades']
  loading: boolean
  error: Parameters<typeof RecentTradesList>[0]['error']
}) {
  return (
    <div data-testid="instance-pedigree-tab">
      {isInstance && instanceId ? (
        <PedigreePanel instanceId={instanceId} sku={entry.sku} />
      ) : (
        <div className="space-y-4">
          <div className="rounded-card border border-line bg-bg/45 p-4">
            <h3 className="font-display text-sm font-semibold text-text">
              Not eligible for Pedigree
            </h3>
            <p className="mt-1 text-xs leading-relaxed text-text2">
              Stacks (stickers, cases, keys and collectibles) do not carry Pedigree timelines or
              curator certificates. Their SKU history is visible on the Global Tape.
            </p>
            <Link
              to={`/tape?sku=${encodeURIComponent(entry.sku)}`}
              className="mt-2 inline-flex items-center gap-1 text-xs font-semibold text-lavender-dim hover:underline"
            >
              Open SKU on Global Tape <ExternalLink className="size-3" aria-hidden />
            </Link>
          </div>
          <div>
            <h4 className="micro-label mb-2 text-text3">Recent public trades</h4>
            <RecentTradesList
              trades={trades}
              loading={loading}
              error={error}
            />
          </div>
        </div>
      )}
    </div>
  )
}
