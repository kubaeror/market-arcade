import { useLocation } from 'react-router-dom'

export function GameResultActionsLocationProbe() {
  const location = useLocation()
  return <output data-testid="location">{`${location.pathname}${location.search}`}</output>
}
