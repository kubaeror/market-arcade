import { useMemo } from 'react'
import { BellRing, X } from 'lucide-react'

import { useCatalogNames } from '../../hooks/useCatalogNames'
import { resolveSkuName } from '../../lib/itemNames'

export function ScreenerAlertsBanner({
  alerts,
  onDismiss,
  onSelectSku,
}: {
  alerts: Array<{ screenId: string; screenName: string; newSkus: string[] }>
  onDismiss: (screenId: string) => void
  onSelectSku: (sku: string) => void
}) {
  const alertSkus = useMemo(
    () => alerts.flatMap((alert) => alert.newSkus),
    [alerts],
  )
  const names = useCatalogNames(alertSkus)
  return (
    <>
      {alerts.length > 0 && (
              <div className="space-y-2">
                {alerts.map((alert) => (
                  <div
                    key={alert.screenId}
                    role="status"
                    className="flex items-start justify-between gap-3 rounded-panel border border-lavender/35 bg-lavender/[0.07] px-4 py-3 text-xs"
                  >
                    <div className="min-w-0">
                      <p className="flex items-center gap-1.5 font-display font-semibold text-lavender">
                        <BellRing className="size-3.5" aria-hidden /> New matches for “{alert.screenName}”
                      </p>
                      <p className="mt-1 break-words text-text2">
                        {alert.newSkus.slice(0, 8).map((sku) => (
                          <button
                            key={sku}
                            type="button"
                            className="num mr-1.5 text-lavender-dim hover:underline"
                            onClick={() => onSelectSku(sku)}
                            title={sku}
                          >
                            {resolveSkuName(sku, names)}
                          </button>
                        ))}
                        {alert.newSkus.length > 8 && ` +${alert.newSkus.length - 8} more`}
                      </p>
                    </div>
                    <button
                      type="button"
                      aria-label="Dismiss alert"
                      onClick={() => onDismiss(alert.screenId)}
                      className="rounded p-0.5 text-text3 hover:text-text"
                    >
                      <X className="size-4" />
                    </button>
                  </div>
                ))}
              </div>
            )}
    </>
  )
}
