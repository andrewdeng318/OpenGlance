import type { SeriesAction } from './series-actions';

export function searchActions(rows: SeriesAction[], query: string) {
  const term = query.trim().toLowerCase();
  if (!term) return rows;
  const owner = /^(?:owner|负责人)\s*[:：]\s*(.*)$/.exec(term);
  if (owner) return rows.filter(row => !!row.owner && row.owner.trim().toLowerCase() === owner[1]);
  if (/^m[1-9]\d*$/.test(term)) {
    return rows.filter(row => row.refs.some(ref => 'm'+ref.number === term));
  }
  return rows.filter(row => [row.title, row.owner].some(value => value?.toLowerCase().includes(term))
    || row.refs.some(ref => ('m'+ref.number).includes(term)));
}
