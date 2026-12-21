/** Armory pass and offer display helpers. */

import type { ArmoryOfferView, ArmoryPass } from '../api/types'
import { formatQty } from './format'

export interface PassProgress {
  creditsEarned: number
  creditsCap: number
  remainingCredits: number
  percent: number
  xpProgress: number
  xpTarget: number
}

export function passProgress(pass: ArmoryPass, creditsPerPass = 40, xpTarget = 4000): PassProgress {
  const earned = pass.credits_earned > 0
    ? pass.credits_earned
    : Math.floor(pass.xp_credit_progress / Math.max(1, xpTarget / Math.max(1, creditsPerPass)))
  const creditsEarned = Math.min(creditsPerPass, Math.max(0, earned))
  const percent = Math.min(100, Math.round((pass.xp_credit_progress / Math.max(1, xpTarget)) * 100))
  return {
    creditsEarned,
    creditsCap: creditsPerPass,
    remainingCredits: Math.max(0, creditsPerPass - creditsEarned),
    percent: pass.completed ? 100 : percent,
    xpProgress: Math.min(xpTarget, pass.xp_credit_progress),
    xpTarget,
  }
}

export function passSlotLabel(activeCount: number, maxActive: number): string {
  return `${activeCount} / ${maxActive} active slots used`
}

export function armoryOfferLimitLabel(offer: Pick<ArmoryOfferView, 'profile_limit' | 'remaining_limit' | 'redeemed'>): string {
  return `${formatQty(offer.redeemed)} redeemed · ${formatQty(offer.remaining_limit)} left of ${formatQty(offer.profile_limit)}`
}

