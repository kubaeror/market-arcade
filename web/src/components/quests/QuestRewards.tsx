import { Award, Coins, Gift, Shield, Sparkles, Star, Users } from 'lucide-react'
import type { ReactNode } from 'react'

import type { RewardDef } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatReward } from '../../lib/quests'
import { Badge } from '../ui/Badge'

const REWARD_ICONS: Record<string, ReactNode> = {
  cash: <Coins className="size-3" aria-hidden />,
  xp: <Star className="size-3" aria-hidden />,
  trust: <Users className="size-3" aria-hidden />,
  armory_credits: <Shield className="size-3" aria-hidden />,
  title: <Award className="size-3" aria-hidden />,
  unlock_contact: <Users className="size-3" aria-hidden />,
  loot: <Gift className="size-3" aria-hidden />,
}

const REWARD_TONES: Record<string, 'lavender' | 'lavender-dim' | 'profit' | 'info' | 'warn' | 'outline'> = {
  cash: 'lavender',
  xp: 'lavender-dim',
  trust: 'info',
  armory_credits: 'warn',
  title: 'lavender',
  unlock_contact: 'profit',
  loot: 'profit',
}

export function RewardChips({
  rewards,
  contactNames = {},
  compact = false,
  className,
}: {
  rewards: RewardDef[]
  contactNames?: Record<string, string>
  compact?: boolean
  className?: string
}) {
  if (rewards.length === 0) {
    return <span className="text-[11px] text-text3">No rewards listed</span>
  }
  return (
    <div className={cn('flex flex-wrap gap-1.5', className)}>
      {rewards.map((reward, index) => {
        const display = formatReward(reward, contactNames)
        const tone = REWARD_TONES[reward.kind] ?? 'outline'
        return (
          <Badge
            key={`${reward.kind}:${index}`}
            tone={tone}
            className={cn('gap-1 py-0.5', compact && 'px-1.5 text-[10px]')}
            title={`${display.label} · ${display.detail}`}
          >
            {REWARD_ICONS[reward.kind] ?? <Sparkles className="size-3" aria-hidden />}
            <span>{display.label}</span>
            {!compact && <span className="font-normal opacity-70">· {display.detail}</span>}
          </Badge>
        )
      })}
    </div>
  )
}
