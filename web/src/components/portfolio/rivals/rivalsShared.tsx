import { errorMessage, isApiError } from '../../../api/client'
import type { BadgeTone } from '../../ui/Badge'

export const CHALLENGE_STATUS_TONE: Record<string, BadgeTone> = {
  offered: 'lavender-dim',
  active: 'lavender',
  completed: 'profit',
  claimed: 'profit',
  declined: 'neutral',
  expired: 'loss',
  failed: 'loss',
}

export function challengeError(error: unknown): string {
  if (isApiError(error)) {
    if (error.code === 'challenge_limit') {
      const max = error.extra<number>('max')
      return `Challenge limit reached${max != null ? ` (max ${max})` : ''}. Claim, decline or finish an existing challenge first.`
    }
    if (error.code === 'challenge_not_available') {
      return 'That challenge is no longer available to accept, decline or claim.'
    }
    if (error.code === 'challenge_not_found') {
      return 'Challenge not found.'
    }
  }
  return errorMessage(error)
}
