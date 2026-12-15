export function frontSignalId(owner: string, recipient: string) {
  return `front:${owner}:${recipient}`;
}

export function frontSystemId(id: unknown) {
  return typeof id === 'string' ? /^front:([\w-]+):[\w-]+$/.exec(id)?.[1] : undefined;
}

// A reconnect replays the last ten seconds, including already expired toasts.
export function acceptFrontEvent(seen: Map<string, number>, id: string, createdAt: string) {
  const time = Date.parse(createdAt);
  if (!Number.isFinite(time)) return true;
  const previous = seen.get(id);
  if (previous !== undefined && previous >= time) return false;
  seen.set(id, time);
  return true;
}
