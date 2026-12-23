// Pure quota data adapter, protocol independent. No inference, credentials or I/O.
const validInt = value => Number.isInteger(value) && value >= 0;
function windowOf(snapshot, duration) {
  const win = [snapshot?.primary, snapshot?.secondary].find(w => w?.windowDurationMins === duration);
  if (!win || !validInt(win.usedPercent) || win.usedPercent > 100 || !validInt(win.resetsAt) || win.resetsAt === 0) return null;
  return { remainingPercent: 100 - win.usedPercent, usedPercent: win.usedPercent, resetsAt: win.resetsAt, windowDurationMins: duration };
}
export function normalizeQuota(reply) {
  const snapshot = reply?.rateLimitsByLimitId?.codex ?? reply?.rateLimits;
  return { fiveHour: windowOf(snapshot, 300), weekly: windowOf(snapshot, 10080) };
}
// Keep one object per actual upstream account. No key ID in this state: keys share quota.
export class QuotaNotice {
  constructor() { this.last = null; this.seen = new Set(); }
  check(before, after, { enabled = true } = {}) {
    const a = before?.fiveHour, b = after?.fiveHour;
    if (!b) return null;
    if (this.last !== b.resetsAt) {
      // Ignore a delayed response from an older window.
      if (this.last !== null && b.resetsAt < this.last) return null;
      this.last = b.resetsAt;
      this.seen.clear();
    }
    if (!enabled || !a || a.resetsAt !== b.resetsAt || b.remainingPercent >= a.remainingPercent) return null;
    const crossed = [80, 60, 40, 20].filter(n => a.remainingPercent > n && b.remainingPercent <= n && !this.seen.has(n));
    if (!crossed.length) return null;
    crossed.forEach(n => this.seen.add(n));
    return { crossed, fiveHour: b, weekly: after.weekly ?? null };
  }
}
