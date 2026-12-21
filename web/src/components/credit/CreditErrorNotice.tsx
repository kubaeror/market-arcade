import { AlertTriangle } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { creditErrorGuidance } from '../../lib/credit'

/** Renders a structured credit API error together with player guidance. */
export function CreditErrorNotice({ error }: { error: unknown }) {
  if (error == null) {
    return null
  }
  const guidance = isApiError(error)
    ? creditErrorGuidance(error.code, error.details)
    : null
  const message = errorMessage(error)
  const showApiMessage = guidance && guidance.guidance !== message
  return (
    <div
      role="alert"
      className="flex items-start gap-2.5 rounded-control border border-loss/30 bg-loss/8 px-3 py-2.5 text-xs"
    >
      <AlertTriangle className="mt-0.5 size-4 shrink-0 text-loss" aria-hidden />
      <div className="min-w-0">
        {guidance ? (
          <>
            <p className="font-display font-semibold text-loss">{guidance.title}</p>
            <p className="mt-0.5 leading-relaxed text-text2">{guidance.guidance}</p>
            {showApiMessage && (
              <p className="mt-1 text-[10px] leading-snug text-text3">Server: {message}</p>
            )}
          </>
        ) : (
          <p className="leading-relaxed text-loss">{message}</p>
        )}
      </div>
    </div>
  )
}
