import { CheckCircle2, ListChecks } from 'lucide-react'

import type { GameProgressionView, MissionCounter } from '../../api/games'
import { formatQty } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'

const COUNTER_LABELS: Record<MissionCounter, string> = {
  cases_opened: 'Cases opened',
  knife_only_cases_opened: 'Knife-only cases opened',
  upgrade_wins: 'Upgrader wins',
  battle_wins: 'Battle wins',
  underdog_wins: 'Underdog wins',
}

export interface GameMissionsPanelProps {
  view: GameProgressionView
  onClaimMission: (missionId: string) => void
  pendingMissionId?: string | null
  disabled?: boolean
}

/** Current-season mission progress with cosmetic/VIP-free XP claim buttons. */
export function GameMissionsPanel({
  view,
  onClaimMission,
  pendingMissionId = null,
  disabled = false,
}: GameMissionsPanelProps) {
  const missions = view.missions
  const buttonDisabled = disabled || pendingMissionId != null

  return (
    <section
      aria-labelledby="game-missions-heading"
      data-testid="game-missions-panel"
      className="min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <p className="micro-label flex items-center gap-1.5 text-lavender-dim">
            <ListChecks className="size-3.5" aria-hidden /> Season track
          </p>
          <h2
            id="game-missions-heading"
            className="mt-1 font-display text-base font-semibold text-text"
          >
            Season missions
          </h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Five season missions tracked from current-season counters. Claims grant season XP and
            cosmetic badges only.
          </p>
        </div>
        <Badge tone="outline">{view.season.name}</Badge>
      </header>

      {missions.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-xs text-text3">
          No season missions are available for this season.
        </p>
      ) : (
        <ul className="space-y-2" aria-label="Season mission list">
          {missions.map((mission) => {
            const progressPercent =
              mission.target > 0
                ? Math.min(100, Math.round((mission.progress / mission.target) * 100))
                : 0
            const state = mission.claimed
              ? 'claimed'
              : mission.complete
                ? 'complete'
                : 'in_progress'
            return (
              <li
                key={mission.id}
                data-testid="mission-item"
                data-mission-id={mission.id}
                data-state={state}
                className="min-w-0 space-y-2 rounded-card border border-line bg-bg/40 p-3"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="text-xs font-semibold text-text">
                      {COUNTER_LABELS[mission.counter] ?? mission.counter}
                    </p>
                    <p className="text-[10px] text-text3">
                      {mission.title_name} · <span className="num">+{formatQty(mission.xp_reward)} XP</span>
                    </p>
                  </div>
                  {mission.claimed ? (
                    <Badge tone="profit">Claimed</Badge>
                  ) : mission.complete ? (
                    <Badge tone="lavender">Complete</Badge>
                  ) : (
                    <Badge tone="outline">In progress</Badge>
                  )}
                </div>
                <div className="space-y-1">
                  <div className="flex items-center justify-between gap-2 text-[10px] text-text3">
                    <span className="num">
                      {formatQty(mission.progress)} / {formatQty(mission.target)}
                    </span>
                    <span className="num">{progressPercent}%</span>
                  </div>
                  <div
                    role="progressbar"
                    aria-label={`Mission progress: ${COUNTER_LABELS[mission.counter] ?? mission.counter}`}
                    aria-valuemin={0}
                    aria-valuemax={mission.target}
                    aria-valuenow={Math.min(mission.progress, mission.target)}
                    className="h-1.5 overflow-hidden rounded-full bg-white/8"
                  >
                    <div
                      className="h-full rounded-full bg-lavender"
                      style={{ width: `${progressPercent}%` }}
                    />
                  </div>
                </div>
                {mission.complete && !mission.claimed && (
                  <Button
                    variant="primary"
                    size="xs"
                    disabled={buttonDisabled}
                    onClick={() => onClaimMission(mission.id)}
                  >
                    Claim mission {mission.title_name}
                  </Button>
                )}
                {mission.claimed && (
                  <p className="inline-flex items-center gap-1 text-[10px] text-profit">
                    <CheckCircle2 className="size-3" aria-hidden /> Reward claimed
                  </p>
                )}
              </li>
            )
          })}
        </ul>
      )}
    </section>
  )
}
