import { Award, Trophy } from 'lucide-react'

import type { GameProgressionView } from '../../api/games'
import { formatQty, formatWorldTime, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'

/** Lifetime game achievements (12) and earned game-owned cosmetic titles and
 * badges. No claim buttons: achievements grant titles/badges automatically. */
export function GameAchievementsPanel({ view }: { view: GameProgressionView }) {
  const earnedCount = view.achievements.filter((achievement) => achievement.earned).length

  return (
    <section
      aria-labelledby="game-achievements-heading"
      data-testid="game-achievements-panel"
      className="min-w-0 space-y-4 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <p className="micro-label flex items-center gap-1.5 text-lavender-dim">
            <Trophy className="size-3.5" aria-hidden /> Lifetime
          </p>
          <h2
            id="game-achievements-heading"
            className="mt-1 font-display text-base font-semibold text-text"
          >
            Achievements
          </h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Lifetime milestones unlock cosmetic game titles and badges automatically.
          </p>
        </div>
        <Badge tone="outline">
          {formatQty(earnedCount)} / {formatQty(view.achievements.length)} earned
        </Badge>
      </div>

      {view.achievements.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-xs text-text3">
          No achievements are available.
        </p>
      ) : (
        <ul className="grid gap-2 md:grid-cols-2" aria-label="Achievement list">
          {view.achievements.map((achievement) => {
            const clampedProgress = Math.min(achievement.progress, achievement.threshold)
            const percent =
              achievement.threshold > 0
                ? Math.min(100, Math.round((clampedProgress / achievement.threshold) * 100))
                : achievement.earned
                  ? 100
                  : 0
            return (
              <li
                key={achievement.id}
                data-testid="achievement-item"
                data-achievement-id={achievement.id}
                data-earned={String(achievement.earned)}
                className={
                  achievement.earned
                    ? 'min-w-0 space-y-2 rounded-card border border-profit/25 bg-profit/6 p-2.5'
                    : 'min-w-0 space-y-2 rounded-card border border-line bg-bg/40 p-2.5'
                }
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="text-xs font-semibold text-text">{achievement.name}</p>
                    <p className="text-[10px] leading-snug text-text3">
                      {achievement.description}
                    </p>
                  </div>
                  {achievement.earned ? (
                    <Badge tone="profit">Earned</Badge>
                  ) : (
                    <Badge tone="outline">Not earned</Badge>
                  )}
                </div>
                <div className="space-y-1">
                  <div className="flex items-center justify-between gap-2 text-[10px] text-text3">
                    <span className="num">
                      {formatQty(clampedProgress)} / {formatQty(achievement.threshold)}
                    </span>
                    <span>{achievement.title_name}</span>
                  </div>
                  <div
                    role="progressbar"
                    aria-label={`Achievement progress: ${achievement.name}`}
                    aria-valuemin={0}
                    aria-valuemax={achievement.threshold}
                    aria-valuenow={clampedProgress}
                    className="h-1.5 overflow-hidden rounded-full bg-white/8"
                  >
                    <div
                      className="h-full rounded-full bg-lavender"
                      style={{ width: `${percent}%` }}
                    />
                  </div>
                </div>
                {achievement.earned && achievement.earned_at_ms != null && (
                  <p className="num text-[10px] text-text3">
                    Earned {formatWorldTime(achievement.earned_at_ms)}
                  </p>
                )}
              </li>
            )
          })}
        </ul>
      )}

      <div className="space-y-2 border-t border-line pt-3">
        <h3 className="flex items-center gap-1.5 font-display text-sm font-semibold text-text">
          <Award className="size-4 text-lavender" aria-hidden /> Titles &amp; badges
        </h3>
        <p className="text-[11px] leading-relaxed text-text3">
          Game-owned cosmetic titles and badges are earned from the Arcade and are separate from
          event titles. They are display-only rewards.
        </p>
        {view.titles.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-3 py-3 text-center text-xs text-text3">
            No titles earned yet. Complete missions, tiers and achievements to collect them.
          </p>
        ) : (
          <ul className="flex flex-wrap gap-2" aria-label="Earned titles and badges">
            {view.titles.map((title) => (
              <li
                key={title.id}
                data-testid="earned-title-item"
                className="min-w-0 rounded-card border border-lavender/25 bg-lavender/8 px-2.5 py-2"
              >
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-xs font-semibold text-text">{title.name}</span>
                  <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
                    {title.kind === 'badge' ? 'Badge' : 'Title'}
                  </Badge>
                </div>
                <p className="num mt-0.5 text-[10px] text-text3">
                  {formatWorldTime(title.earned_at_ms)}
                  {title.season_id
                    ? ` · ${
                        title.season_id === view.season.id
                          ? view.season.name
                          : humanizeKey(title.season_id)
                      }`
                    : ''}
                </p>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  )
}
